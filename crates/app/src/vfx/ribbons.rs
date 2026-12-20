//! Single-mesh batched tapering vector ribbon trails (`1` draw call for up to 96 trails).
//!
//! Uses inline ring buffers (`[Vec2; MAX_RIBBON_POINTS]`) per entity, reused scratch `Vec`s
//! on [`RibbonBatchState`], and in-place `Mesh` attribute mutations so 200-ship battles incur
//! zero per-frame heap allocations.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::ecs::system::SystemParam;
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use domain::fleet::FleetUnitKind;
use domain::models::AlienType;
use domain::progression::ShipHullId;
use domain::settings::RibbonQuality;
use sim::{
    Alien, DashState, FleetUnit, HomingRocket, Player, PlayerDestroyedMessage, PlayerLoadout,
    Position2D, SectorChangedMessage, ShipHullChangedMessage, SimPaused,
};

use crate::gizmos::compute_visible_aabb_with_margin;
use crate::settings::AppSettings;
use crate::visuals::VectorAssets;

pub const MAX_RIBBON_POINTS: usize = 14;
pub const SHORT_RIBBON_POINTS: usize = 6;
const RIBBON_SAMPLE_INTERVAL: f32 = 1.0 / 45.0;
const MAX_RENDERED_RIBBONS: usize = 96;
const MIN_SAMPLE_DIST_SQ: f32 = 4.0; // 2.0px
const TELEPORT_RESET_DIST_SQ: f32 = 180.0 * 180.0;
const IDLE_CLEAR_SECS: f32 = 0.22;
const RIBBON_CULL_MARGIN_PX: f32 = 200.0;

/// Returns the stern thruster nozzle offset behind center for each player flagship hull.
#[must_use]
pub const fn player_hull_rear_offset(hull: ShipHullId) -> f32 {
    match hull {
        ShipHullId::DartMk1 => 14.0,
        ShipHullId::Valkyrie => 18.0,
        ShipHullId::Bastion => 24.0,
        ShipHullId::AegisTitan => 32.0,
    }
}

/// Marker on entities that intentionally do not emit a ribbon trail so `attach_ribbon_trails_system`
/// skips re-scanning them every frame.
#[derive(Component)]
pub struct NoRibbonTrail;

/// Fixed-capacity inline ribbon trail ring buffer (zero per-entity `Vec` allocations).
#[derive(Component, Debug, Clone, Copy)]
pub struct RibbonTrail {
    pub points: [Vec2; MAX_RIBBON_POINTS],
    pub len: usize,
    pub sample_timer: f32,
    pub idle_timer: f32,
    pub color_rgb: [f32; 3],
    pub base_half_width: f32,
    pub rear_offset: f32,
    pub priority: u8,
}

impl RibbonTrail {
    #[must_use]
    pub const fn new(
        color_rgb: [f32; 3],
        base_half_width: f32,
        rear_offset: f32,
        priority: u8,
    ) -> Self {
        Self {
            points: [Vec2::ZERO; MAX_RIBBON_POINTS],
            len: 0,
            sample_timer: 0.0,
            idle_timer: 0.0,
            color_rgb,
            base_half_width,
            rear_offset,
            priority,
        }
    }

    pub fn push_point(&mut self, pt: Vec2, max_len: usize) {
        let cap = max_len.clamp(1, MAX_RIBBON_POINTS);
        let new_len = (self.len + 1).min(cap);
        for i in (1..new_len).rev() {
            self.points[i] = self.points[i - 1];
        }
        self.points[0] = pt;
        self.len = new_len;
    }

    pub fn clear(&mut self) {
        self.len = 0;
        self.sample_timer = 0.0;
        self.idle_timer = 0.0;
    }
}

/// Marker on the single batched ribbon mesh entity.
#[derive(Component)]
pub struct RibbonBatchEntity;

/// Pre-allocated dynamic ribbon mesh handle and reusable scratch buffers.
#[derive(Resource)]
pub struct RibbonBatchState {
    pub mesh_handle: Handle<Mesh>,
    positions: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
    candidates: Vec<(u8, Entity)>,
    last_quality: RibbonQuality,
    mesh_has_geometry: bool,
}

/// Pure geometry helper emitting a smooth tapering triangle strip for one ribbon trail.
///
/// Width tapers from `base_half_width` at `pts[0]` (nozzle) to `0.2px` at the tail (`t = 1.0`).
/// Alpha fades linearly from `0.85` at the nozzle to `0.0` at the tail with a brighter head tint.
pub fn append_ribbon_strip(
    positions: &mut Vec<[f32; 3]>,
    colors: &mut Vec<[f32; 4]>,
    indices: &mut Vec<u32>,
    pts: &[Vec2],
    base_half_width: f32,
    color_rgb: [f32; 3],
) {
    let n = pts.len();
    if n < 2 {
        return;
    }
    let base = positions.len() as u32;
    let inv_last = 1.0 / ((n - 1) as f32);

    for i in 0..n {
        let dir = if i == 0 {
            pts[0] - pts[1]
        } else if i + 1 == n {
            pts[i - 1] - pts[i]
        } else {
            pts[i - 1] - pts[i + 1]
        };
        let norm = dir.normalize_or(Vec2::X);
        let perp = Vec2::new(-norm.y, norm.x);

        let t = (i as f32) * inv_last;
        let half_w = base_half_width * (1.0 - t) + 0.2 * t;
        let alpha = 0.85 * (1.0 - t);
        let hot = (1.0 - t * 3.0).max(0.0) * 0.65;
        let color = [
            color_rgb[0] + hot,
            color_rgb[1] + hot,
            color_rgb[2] + hot,
            alpha,
        ];

        let left = pts[i] + perp * half_w;
        let right = pts[i] - perp * half_w;
        positions.push([left.x, left.y, 4.5]);
        positions.push([right.x, right.y, 4.5]);
        colors.push(color);
        colors.push(color);
    }

    for i in 0..(n - 1) as u32 {
        let v = base + i * 2;
        indices.extend_from_slice(&[v, v + 1, v + 2, v + 1, v + 3, v + 2]);
    }
}

/// Builds an empty pre-allocated dynamic ribbon [`Mesh`] with capacity for `MAX_RENDERED_RIBBONS`.
fn build_empty_ribbon_mesh() -> Mesh {
    let max_verts = MAX_RENDERED_RIBBONS * MAX_RIBBON_POINTS * 2;
    let max_indices = MAX_RENDERED_RIBBONS * MAX_RIBBON_POINTS * 6;
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        Vec::<[f32; 3]>::with_capacity(max_verts),
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_NORMAL,
        Vec::<[f32; 3]>::with_capacity(max_verts),
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_UV_0,
        Vec::<[f32; 2]>::with_capacity(max_verts),
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_COLOR,
        Vec::<[f32; 4]>::with_capacity(max_verts),
    );
    mesh.insert_indices(Indices::U32(Vec::with_capacity(max_indices)));
    mesh
}

/// Mutates a dynamic ribbon [`Mesh`]'s vertex and index buffers in place without heap allocations.
pub(crate) fn write_ribbon_buffers_to_mesh(
    mesh: &mut Mesh,
    positions: &[[f32; 3]],
    colors: &[[f32; 4]],
    indices: &[u32],
) {
    let count = positions.len();
    if let Some(VertexAttributeValues::Float32x3(dst)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
    {
        dst.clear();
        dst.extend_from_slice(positions);
    }
    if let Some(VertexAttributeValues::Float32x3(dst)) = mesh.attribute_mut(Mesh::ATTRIBUTE_NORMAL)
    {
        dst.resize(count, [0.0, 0.0, 1.0]);
    }
    if let Some(VertexAttributeValues::Float32x2(dst)) = mesh.attribute_mut(Mesh::ATTRIBUTE_UV_0) {
        dst.resize(count, [0.0, 0.0]);
    }
    if let Some(VertexAttributeValues::Float32x4(dst)) = mesh.attribute_mut(Mesh::ATTRIBUTE_COLOR) {
        dst.clear();
        dst.extend_from_slice(colors);
    }
    if let Some(Indices::U32(dst)) = mesh.indices_mut() {
        dst.clear();
        dst.extend_from_slice(indices);
    }
}

pub(super) fn init_ribbon_batch_system(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    settings: Res<AppSettings>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let mesh_handle = meshes.add(build_empty_ribbon_mesh());
    commands.spawn((
        RibbonBatchEntity,
        NoFrustumCulling,
        Mesh2d(mesh_handle.clone()),
        MeshMaterial2d(assets.ribbon_mat.clone()),
        Transform::IDENTITY,
    ));
    commands.insert_resource(RibbonBatchState {
        mesh_handle,
        positions: Vec::with_capacity(MAX_RENDERED_RIBBONS * MAX_RIBBON_POINTS * 2),
        colors: Vec::with_capacity(MAX_RENDERED_RIBBONS * MAX_RIBBON_POINTS * 2),
        indices: Vec::with_capacity(MAX_RENDERED_RIBBONS * MAX_RIBBON_POINTS * 6),
        candidates: Vec::with_capacity(256),
        last_quality: settings.graphics.engine_ribbons,
        mesh_has_geometry: false,
    });
}

type RibbonAttachQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Option<&'static Player>,
        Option<&'static HomingRocket>,
        Option<&'static FleetUnit>,
        Option<&'static Alien>,
    ),
    (
        Without<RibbonTrail>,
        Without<NoRibbonTrail>,
        Or<(
            With<Player>,
            With<HomingRocket>,
            With<FleetUnit>,
            With<Alien>,
        )>,
    ),
>;

pub(super) fn attach_ribbon_trails_system(
    mut commands: Commands,
    loadout: Res<PlayerLoadout>,
    q: RibbonAttachQuery<'_, '_>,
) {
    for (entity, player, rocket, fleet, alien) in &q {
        let trail = if player.is_some() {
            Some(RibbonTrail::new(
                [0.45, 2.5, 3.4],
                5.5,
                player_hull_rear_offset(loadout.active_hull),
                2,
            ))
        } else if rocket.is_some() {
            Some(RibbonTrail::new([3.4, 1.35, 0.25], 3.6, 6.0, 2))
        } else if let Some(unit) = fleet {
            match unit.kind {
                FleetUnitKind::VanguardInterceptor => {
                    Some(RibbonTrail::new([0.45, 2.2, 3.2], 3.2, 11.0, 1))
                }
                FleetUnitKind::AegisSupportDrone => {
                    Some(RibbonTrail::new([0.25, 2.4, 2.0], 3.0, 8.0, 1))
                }
                FleetUnitKind::SiegeFrigate => {
                    Some(RibbonTrail::new([0.35, 1.8, 3.0], 4.6, 18.0, 1))
                }
            }
        } else if let Some(a) = alien {
            match a.alien_type {
                AlienType::Swarmer => Some(RibbonTrail::new([3.0, 0.95, 0.25], 2.9, 10.0, 0)),
                AlienType::Skirmisher => Some(RibbonTrail::new([3.0, 2.3, 0.35], 3.1, 14.0, 0)),
                AlienType::Sniper => Some(RibbonTrail::new([3.2, 0.30, 0.55], 3.4, 15.0, 0)),
                _ => None,
            }
        } else {
            None
        };

        if let Some(ribbon) = trail {
            commands.entity(entity).insert(ribbon);
        } else {
            commands.entity(entity).insert(NoRibbonTrail);
        }
    }
}

type RibbonSampleQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut RibbonTrail,
        &'static Position2D,
        &'static Transform,
        Option<&'static DashState>,
        Has<Player>,
    ),
>;

#[derive(SystemParam)]
pub(super) struct RibbonUpdateResources<'w, 's> {
    time: Res<'w, Time>,
    paused: Res<'w, SimPaused>,
    settings: Res<'w, AppSettings>,
    batch: ResMut<'w, RibbonBatchState>,
    meshes: ResMut<'w, Assets<Mesh>>,
    sector_changed: MessageReader<'w, 's, SectorChangedMessage>,
    player_destroyed: MessageReader<'w, 's, PlayerDestroyedMessage>,
    hull_changed: MessageReader<'w, 's, ShipHullChangedMessage>,
}

pub(super) fn update_and_build_ribbon_mesh_system(
    mut res: RibbonUpdateResources,
    camera_q: Query<(&Transform, &Projection), With<Camera2d>>,
    mut batch_vis_q: Query<&mut Visibility, With<RibbonBatchEntity>>,
    mut trails_q: RibbonSampleQuery<'_, '_>,
) {
    // Always fully drain event cursors regardless of pause or RibbonQuality.
    let sector_warped = res.sector_changed.read().count() > 0;
    let player_died = res.player_destroyed.read().count() > 0;
    let new_hull = res.hull_changed.read().last().map(|m| m.hull);

    let mut events_mutated = false;
    if sector_warped || player_died || new_hull.is_some() {
        for (_, mut trail, _, _, _, is_player) in &mut trails_q {
            if sector_warped && trail.len > 0 {
                trail.clear();
                events_mutated = true;
            }
            if is_player {
                if let Some(hull) = new_hull {
                    trail.rear_offset = player_hull_rear_offset(hull);
                    trail.clear();
                    events_mutated = true;
                }
                if player_died && trail.len > 0 {
                    trail.clear();
                    events_mutated = true;
                }
            }
        }
    }

    let quality = res.settings.graphics.engine_ribbons;
    let quality_changed = res.batch.last_quality != quality;
    res.batch.last_quality = quality;

    let max_len = match quality {
        RibbonQuality::Off => {
            if let Ok(mut vis) = batch_vis_q.single_mut()
                && *vis != Visibility::Hidden
            {
                *vis = Visibility::Hidden;
            }
            for (_, mut trail, ..) in &mut trails_q {
                if trail.len > 0 {
                    trail.clear();
                }
            }
            if (res.batch.mesh_has_geometry || quality_changed)
                && let Some(mut mesh) = res.meshes.get_mut(&res.batch.mesh_handle)
            {
                write_ribbon_buffers_to_mesh(&mut mesh, &[], &[], &[]);
                res.batch.mesh_has_geometry = false;
            }
            return;
        }
        RibbonQuality::Short => SHORT_RIBBON_POINTS,
        RibbonQuality::Full => MAX_RIBBON_POINTS,
    };

    if let Ok(mut vis) = batch_vis_q.single_mut()
        && *vis != Visibility::Inherited
    {
        *vis = Visibility::Inherited;
    }

    let playing = !res.paused.0;
    if !playing && !quality_changed && !events_mutated {
        return;
    }

    let dt = res.time.delta_secs();
    let viewport = camera_q
        .single()
        .ok()
        .map(|(tf, proj)| compute_visible_aabb_with_margin(tf, proj, RIBBON_CULL_MARGIN_PX));

    res.batch.candidates.clear();
    for (entity, mut trail, pos, tf, dash_opt, _) in &mut trails_q {
        if playing {
            let forward = (tf.rotation * Vec3::X).truncate().normalize_or(Vec2::X);
            let nozzle = pos.0 - forward * trail.rear_offset;
            let is_dashing = dash_opt.is_some_and(DashState::is_dashing);

            if trail.len > 0 {
                let dist_sq = trail.points[0].distance_squared(nozzle);
                if dist_sq > TELEPORT_RESET_DIST_SQ && !is_dashing {
                    trail.clear();
                }
            }

            trail.sample_timer += dt;
            if trail.sample_timer >= RIBBON_SAMPLE_INTERVAL || is_dashing {
                trail.sample_timer = 0.0;
                let moved = trail.len == 0
                    || trail.points[0].distance_squared(nozzle) >= MIN_SAMPLE_DIST_SQ;
                if moved {
                    trail.push_point(nozzle, max_len);
                    trail.idle_timer = 0.0;
                } else {
                    trail.idle_timer += RIBBON_SAMPLE_INTERVAL;
                    if trail.idle_timer >= IDLE_CLEAR_SECS {
                        trail.clear();
                    }
                }
            } else if trail.len > max_len {
                trail.len = max_len;
            }
        } else if trail.len > max_len {
            trail.len = max_len;
        }

        if trail.len >= 2 && viewport.is_none_or(|v| v.contains(pos.0)) {
            res.batch.candidates.push((trail.priority, entity));
        }
    }

    // Prioritize Player & Homing Rockets (2) > Fleet (1) > Aliens (0), deterministic Entity tie-break.
    if res.batch.candidates.len() > MAX_RENDERED_RIBBONS {
        res.batch
            .candidates
            .sort_unstable_by_key(|&(prio, entity)| (std::cmp::Reverse(prio), entity));
        res.batch.candidates.truncate(MAX_RENDERED_RIBBONS);
    }

    let RibbonBatchState {
        ref mesh_handle,
        ref mut positions,
        ref mut colors,
        ref mut indices,
        ref candidates,
        ref mut mesh_has_geometry,
        ..
    } = *res.batch;

    positions.clear();
    colors.clear();
    indices.clear();

    for &(_, entity) in candidates.iter() {
        if let Ok((_, trail, ..)) = trails_q.get(entity) {
            append_ribbon_strip(
                positions,
                colors,
                indices,
                &trail.points[..trail.len],
                trail.base_half_width,
                trail.color_rgb,
            );
        }
    }

    let has_geo = !positions.is_empty();
    if has_geo || *mesh_has_geometry || quality_changed {
        if let Some(mut mesh) = res.meshes.get_mut(mesh_handle) {
            write_ribbon_buffers_to_mesh(&mut mesh, positions, colors, indices);
        }
        *mesh_has_geometry = has_geo;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn append_ribbon_strip_tapers_fades_and_handles_short_inputs() {
        let mut pos = Vec::new();
        let mut col = Vec::new();
        let mut idx = Vec::new();

        append_ribbon_strip(&mut pos, &mut col, &mut idx, &[], 5.0, [0.4, 2.0, 3.0]);
        assert!(pos.is_empty() && col.is_empty() && idx.is_empty());

        append_ribbon_strip(
            &mut pos,
            &mut col,
            &mut idx,
            &[Vec2::ZERO],
            5.0,
            [0.4, 2.0, 3.0],
        );
        assert!(pos.is_empty() && col.is_empty() && idx.is_empty());

        let pts = [
            Vec2::new(30.0, 0.0),
            Vec2::new(20.0, 0.0),
            Vec2::new(10.0, 0.0),
            Vec2::new(0.0, 0.0),
        ];
        append_ribbon_strip(&mut pos, &mut col, &mut idx, &pts, 5.0, [0.4, 2.0, 3.0]);

        assert_eq!(pos.len(), pts.len() * 2);
        assert_eq!(col.len(), pos.len());
        assert_eq!(idx.len(), (pts.len() - 1) * 6);
        for &i in &idx {
            assert!((i as usize) < pos.len());
        }

        let head_half_w = (pos[0][1] - pos[1][1]).abs() * 0.5;
        let tail_half_w = (pos[pos.len() - 2][1] - pos[pos.len() - 1][1]).abs() * 0.5;
        assert!((head_half_w - 5.0).abs() < 1e-4);
        assert!((tail_half_w - 0.2).abs() < 1e-4);
        assert!((col[0][3] - 0.85).abs() < 1e-4);
        assert!(col[col.len() - 1][3].abs() < 1e-5);
    }

    #[test]
    fn ribbon_trail_push_point_respects_short_and_full_caps() {
        let mut trail = RibbonTrail::new([1.0, 1.0, 1.0], 3.0, 8.0, 1);
        for i in 0..20 {
            trail.push_point(Vec2::new(i as f32, 0.0), SHORT_RIBBON_POINTS);
        }
        assert_eq!(trail.len, SHORT_RIBBON_POINTS);
        assert_eq!(trail.points[0], Vec2::new(19.0, 0.0));

        trail.clear();
        assert_eq!(trail.len, 0);
        for i in 0..20 {
            trail.push_point(Vec2::new(i as f32, 0.0), MAX_RIBBON_POINTS);
        }
        assert_eq!(trail.len, MAX_RIBBON_POINTS);
        assert_eq!(trail.points[0], Vec2::new(19.0, 0.0));
        assert_eq!(trail.points[MAX_RIBBON_POINTS - 1], Vec2::new(6.0, 0.0));
    }

    #[test]
    fn in_place_ribbon_mesh_rebuild_preserves_attribute_length_parity() {
        let mut mesh = build_empty_ribbon_mesh();

        // 0 trails -> all buffers empty with parity
        write_ribbon_buffers_to_mesh(&mut mesh, &[], &[], &[]);
        assert_eq!(mesh.count_vertices(), 0);
        assert!(matches!(mesh.indices(), Some(Indices::U32(v)) if v.is_empty()));

        // Non-empty trail -> NORMAL, UV_0, POSITION, COLOR all match exact vertex count
        let mut pos = Vec::new();
        let mut col = Vec::new();
        let mut idx = Vec::new();
        let pts = [
            Vec2::new(40.0, 0.0),
            Vec2::new(20.0, 0.0),
            Vec2::new(0.0, 0.0),
        ];
        append_ribbon_strip(&mut pos, &mut col, &mut idx, &pts, 4.0, [0.4, 2.2, 3.4]);
        write_ribbon_buffers_to_mesh(&mut mesh, &pos, &col, &idx);

        let expected_verts = pts.len() * 2;
        assert_eq!(mesh.count_vertices(), expected_verts);
        let Some(VertexAttributeValues::Float32x3(normals)) =
            mesh.attribute(Mesh::ATTRIBUTE_NORMAL)
        else {
            panic!("missing Float32x3 NORMAL");
        };
        let Some(VertexAttributeValues::Float32x2(uvs)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            panic!("missing Float32x2 UV_0");
        };
        let Some(VertexAttributeValues::Float32x4(colors)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR)
        else {
            panic!("missing Float32x4 COLOR");
        };
        assert_eq!(normals.len(), expected_verts);
        assert_eq!(uvs.len(), expected_verts);
        assert_eq!(colors.len(), expected_verts);
        assert!(normals.iter().all(|n| *n == [0.0, 0.0, 1.0]));
        assert!(uvs.iter().all(|u| *u == [0.0, 0.0]));

        // Shrinking back to 0 trails clears all attributes cleanly
        write_ribbon_buffers_to_mesh(&mut mesh, &[], &[], &[]);
        assert_eq!(mesh.count_vertices(), 0);
        let Some(VertexAttributeValues::Float32x3(normals)) =
            mesh.attribute(Mesh::ATTRIBUTE_NORMAL)
        else {
            panic!("missing Float32x3 NORMAL");
        };
        let Some(VertexAttributeValues::Float32x2(uvs)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            panic!("missing Float32x2 UV_0");
        };
        assert!(normals.is_empty());
        assert!(uvs.is_empty());
    }

    #[test]
    fn player_hull_rear_offsets_match_hull_stern_nozzles() {
        assert_eq!(player_hull_rear_offset(ShipHullId::DartMk1), 14.0);
        assert_eq!(player_hull_rear_offset(ShipHullId::Valkyrie), 18.0);
        assert_eq!(player_hull_rear_offset(ShipHullId::Bastion), 24.0);
        assert_eq!(player_hull_rear_offset(ShipHullId::AegisTitan), 32.0);
    }

    #[test]
    fn simultaneous_sector_warp_and_hull_change_updates_player_rear_offset() {
        let mut app = App::new();
        let mut meshes = Assets::<Mesh>::default();
        let mesh_handle = meshes.add(build_empty_ribbon_mesh());
        let settings = domain::settings::DisplaySettings::default();
        app.insert_resource(Time::<()>::default())
            .insert_resource(SimPaused(false))
            .insert_resource(AppSettings(settings))
            .insert_resource(meshes)
            .insert_resource(RibbonBatchState {
                mesh_handle,
                positions: Vec::new(),
                colors: Vec::new(),
                indices: Vec::new(),
                candidates: Vec::new(),
                last_quality: settings.graphics.engine_ribbons,
                mesh_has_geometry: false,
            })
            .add_message::<SectorChangedMessage>()
            .add_message::<PlayerDestroyedMessage>()
            .add_message::<ShipHullChangedMessage>()
            .add_systems(Update, update_and_build_ribbon_mesh_system);

        let mut initial_trail = RibbonTrail::new(
            [0.45, 2.5, 3.4],
            5.5,
            player_hull_rear_offset(ShipHullId::DartMk1),
            2,
        );
        initial_trail.push_point(Vec2::new(10.0, 0.0), MAX_RIBBON_POINTS);
        initial_trail.push_point(Vec2::new(20.0, 0.0), MAX_RIBBON_POINTS);

        let player_entity = app
            .world_mut()
            .spawn((
                Player,
                initial_trail,
                Position2D(Vec2::ZERO),
                Transform::IDENTITY,
            ))
            .id();

        app.world_mut().write_message(SectorChangedMessage {
            from: domain::sector::SectorId::AmberBelt,
            to: domain::sector::SectorId::FrontierBay,
            arrival_pos: Vec2::ZERO,
        });
        app.world_mut().write_message(ShipHullChangedMessage {
            hull: ShipHullId::AegisTitan,
        });

        app.update();

        let trail = app
            .world()
            .get::<RibbonTrail>(player_entity)
            .expect("player ribbon trail exists");
        assert_eq!(
            trail.rear_offset,
            player_hull_rear_offset(ShipHullId::AegisTitan),
            "hull swap on the same frame as sector warp must still update rear_offset"
        );
        assert_eq!(trail.len, 0, "sector warp must clear stale trail points");
    }
}
