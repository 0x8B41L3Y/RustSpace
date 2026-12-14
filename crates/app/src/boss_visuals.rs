//! Procedural 2D neon vector meshes, cached HDR materials, animations, and
//! viewport-culled combat telegraph gizmos for Bosses, Shield Pylons, Swarmer lunges,
//! and Juggernaut 5-bolt barrages.

use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use domain::ai::{JUGGERNAUT_BARRAGE_BOLT_COUNT, JUGGERNAUT_BARRAGE_SPREAD_RAD};
use domain::boss::{
    BOSS_BEAM_ARC_RAD, BOSS_BEAM_HALF_WIDTH, BOSS_BEAM_SWEEP_SECS, BossPhase, BossProfileId,
    boss_profile, calculate_sweeping_beam_angle,
};
use domain::projectile::calculate_spread_angle;
use domain::status_effects::StatusEffectKind;
use sim::{
    Alien, Boss, BossShieldPylon, BossSweepingBeam, Health, JuggernautBarrage, Position2D, Shield,
    StatusEffects, SwarmerLunge,
};

use crate::vfx::HitFlash;
use crate::visuals::VectorAssets;

const CULL_MARGIN_PX: f32 = 220.0;

#[derive(Component)]
pub struct BossInnerRing;

/// Pre-allocated procedural vector meshes and HDR materials for all 3 Boss profiles & Shield Pylons.
#[derive(Resource)]
pub struct BossVectorAssets {
    pub amber_overseer_mesh: Handle<Mesh>,
    pub crimson_leviathan_mesh: Handle<Mesh>,
    pub galaxy_warden_mesh: Handle<Mesh>,
    pub boss_inner_ring_mesh: Handle<Mesh>,
    pub boss_core_mesh: Handle<Mesh>,
    pub pylon_mesh: Handle<Mesh>,
    pub pylon_core_mesh: Handle<Mesh>,

    pub amber_hull_mat: Handle<ColorMaterial>,
    pub amber_accent_mat: Handle<ColorMaterial>,
    pub crimson_hull_mat: Handle<ColorMaterial>,
    pub crimson_accent_mat: Handle<ColorMaterial>,
    pub warden_hull_mat: Handle<ColorMaterial>,
    pub warden_accent_mat: Handle<ColorMaterial>,
    pub pylon_mat: Handle<ColorMaterial>,
    pub pylon_core_mat: Handle<ColorMaterial>,
    pub invulnerable_hull_mat: Handle<ColorMaterial>,
    pub overdrive_hull_mat: Handle<ColorMaterial>,
}

impl BossVectorAssets {
    #[must_use]
    pub fn hull_mesh(&self, profile: BossProfileId) -> Handle<Mesh> {
        match profile {
            BossProfileId::AmberOverseer => self.amber_overseer_mesh.clone(),
            BossProfileId::CrimsonLeviathan => self.crimson_leviathan_mesh.clone(),
            BossProfileId::GalaxyGateWarden => self.galaxy_warden_mesh.clone(),
        }
    }

    #[must_use]
    pub fn hull_mat(&self, profile: BossProfileId) -> Handle<ColorMaterial> {
        match profile {
            BossProfileId::AmberOverseer => self.amber_hull_mat.clone(),
            BossProfileId::CrimsonLeviathan => self.crimson_hull_mat.clone(),
            BossProfileId::GalaxyGateWarden => self.warden_hull_mat.clone(),
        }
    }

    #[must_use]
    pub fn accent_mat(&self, profile: BossProfileId) -> Handle<ColorMaterial> {
        match profile {
            BossProfileId::AmberOverseer => self.amber_accent_mat.clone(),
            BossProfileId::CrimsonLeviathan => self.crimson_accent_mat.clone(),
            BossProfileId::GalaxyGateWarden => self.warden_accent_mat.clone(),
        }
    }
}

fn build_2d_mesh(vertices: &[[f32; 3]], indices: &[u32]) -> Mesh {
    let normals = vec![[0.0, 0.0, 1.0]; vertices.len()];
    let uvs = vec![[0.0, 0.0]; vertices.len()];
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vertices.to_vec());
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_indices(Indices::U32(indices.to_vec()));
    mesh
}

fn build_amber_overseer_mesh() -> Mesh {
    // Broad swept command hull with heavy forward mandible crests (~64px radius)
    let vertices = [
        [0.0, 0.0, 0.0],     // 0: center
        [66.0, 10.0, 0.0],   // 1: upper mandible tip
        [44.0, 26.0, 0.0],   // 2: upper bow shoulder
        [10.0, 58.0, 0.0],   // 3: upper wingtip
        [-34.0, 48.0, 0.0],  // 4: upper aft pylon
        [-58.0, 18.0, 0.0],  // 5: upper stern
        [-48.0, 0.0, 0.0],   // 6: stern core
        [-58.0, -18.0, 0.0], // 7: lower stern
        [-34.0, -48.0, 0.0], // 8: lower aft pylon
        [10.0, -58.0, 0.0],  // 9: lower wingtip
        [44.0, -26.0, 0.0],  // 10: lower bow shoulder
        [66.0, -10.0, 0.0],  // 11: lower mandible tip
        [34.0, 0.0, 0.0],    // 12: recessed emitter mouth
    ];
    let indices = [
        0, 12, 1, 0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 5, 0, 5, 6, 0, 6, 7, 0, 7, 8, 0, 8, 9, 0, 9, 10,
        0, 10, 11, 0, 11, 12,
    ];
    build_2d_mesh(&vertices, &indices)
}

fn build_crimson_leviathan_mesh() -> Mesh {
    // Razor-spined dreadnought silhouette (~72px radius)
    let vertices = [
        [0.0, 0.0, 0.0],     // 0: core
        [74.0, 0.0, 0.0],    // 1: prow lance
        [42.0, 22.0, 0.0],   // 2: upper bow
        [24.0, 66.0, 0.0],   // 3: upper forward spine
        [-14.0, 44.0, 0.0],  // 4: upper waist
        [-48.0, 62.0, 0.0],  // 5: upper rear fin
        [-68.0, 16.0, 0.0],  // 6: upper thruster
        [-52.0, 0.0, 0.0],   // 7: stern notch
        [-68.0, -16.0, 0.0], // 8: lower thruster
        [-48.0, -62.0, 0.0], // 9: lower rear fin
        [-14.0, -44.0, 0.0], // 10: lower waist
        [24.0, -66.0, 0.0],  // 11: lower forward spine
        [42.0, -22.0, 0.0],  // 12: lower bow
    ];
    let mut indices = Vec::with_capacity(36);
    for i in 1..=12u32 {
        let next = if i == 12 { 1 } else { i + 1 };
        indices.extend_from_slice(&[0, i, next]);
    }
    build_2d_mesh(&vertices, &indices)
}

fn build_galaxy_warden_mesh() -> Mesh {
    // Symmetrical 8-sided fortified gate citadel (~68px radius)
    let mut vertices = Vec::with_capacity(17);
    vertices.push([0.0, 0.0, 0.0]);
    for i in 0..16 {
        let a = (i as f32 / 16.0) * TAU;
        let r = if i % 2 == 0 { 68.0 } else { 48.0 };
        vertices.push([a.cos() * r, a.sin() * r, 0.0]);
    }
    let mut indices = Vec::with_capacity(48);
    for i in 0..16u32 {
        indices.push(0);
        indices.push(1 + i);
        indices.push(1 + ((i + 1) % 16));
    }
    build_2d_mesh(&vertices, &indices)
}

fn build_shield_pylon_mesh() -> Mesh {
    let mut vertices = Vec::with_capacity(13);
    vertices.push([0.0, 0.0, 0.0]);
    for i in 0..12 {
        let a = (i as f32 / 12.0) * TAU;
        let r = if i % 2 == 0 { 24.0 } else { 14.0 };
        vertices.push([a.cos() * r, a.sin() * r, 0.0]);
    }
    let mut indices = Vec::with_capacity(36);
    for i in 0..12u32 {
        indices.push(0);
        indices.push(1 + i);
        indices.push(1 + ((i + 1) % 12));
    }
    build_2d_mesh(&vertices, &indices)
}

pub fn init_boss_vector_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    let amber = boss_profile(BossProfileId::AmberOverseer);
    let crimson = boss_profile(BossProfileId::CrimsonLeviathan);
    let warden = boss_profile(BossProfileId::GalaxyGateWarden);

    let to_hdr = |rgb: [f32; 3]| Color::srgb(rgb[0], rgb[1], rgb[2]);

    commands.insert_resource(BossVectorAssets {
        amber_overseer_mesh: meshes.add(build_amber_overseer_mesh()),
        crimson_leviathan_mesh: meshes.add(build_crimson_leviathan_mesh()),
        galaxy_warden_mesh: meshes.add(build_galaxy_warden_mesh()),
        boss_inner_ring_mesh: meshes.add(Annulus::new(26.0, 34.0)),
        boss_core_mesh: meshes.add(Circle::new(15.0)),
        pylon_mesh: meshes.add(build_shield_pylon_mesh()),
        pylon_core_mesh: meshes.add(Circle::new(7.5)),

        amber_hull_mat: materials.add(ColorMaterial::from_color(to_hdr(amber.primary_color_rgb))),
        amber_accent_mat: materials.add(ColorMaterial::from_color(to_hdr(amber.accent_color_rgb))),
        crimson_hull_mat: materials
            .add(ColorMaterial::from_color(to_hdr(crimson.primary_color_rgb))),
        crimson_accent_mat: materials
            .add(ColorMaterial::from_color(to_hdr(crimson.accent_color_rgb))),
        warden_hull_mat: materials.add(ColorMaterial::from_color(to_hdr(warden.primary_color_rgb))),
        warden_accent_mat: materials
            .add(ColorMaterial::from_color(to_hdr(warden.accent_color_rgb))),
        pylon_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.35, 2.7, 3.4))),
        pylon_core_mat: materials.add(ColorMaterial::from_color(Color::srgb(2.6, 3.2, 3.8))),
        invulnerable_hull_mat: materials.add(ColorMaterial::from_color(Color::srgb(2.8, 2.6, 1.4))),
        overdrive_hull_mat: materials.add(ColorMaterial::from_color(Color::srgb(3.4, 0.35, 0.95))),
    });
}

pub fn attach_boss_and_pylon_visuals(
    mut commands: Commands,
    boss_assets: Res<BossVectorAssets>,
    boss_q: Query<(Entity, &Boss), Without<Mesh2d>>,
    pylon_q: Query<Entity, (With<BossShieldPylon>, Without<Mesh2d>)>,
) {
    for (entity, boss) in &boss_q {
        commands
            .entity(entity)
            .insert((
                Mesh2d(boss_assets.hull_mesh(boss.profile)),
                MeshMaterial2d(boss_assets.hull_mat(boss.profile)),
            ))
            .with_children(|parent| {
                parent.spawn((
                    BossInnerRing,
                    Mesh2d(boss_assets.boss_inner_ring_mesh.clone()),
                    MeshMaterial2d(boss_assets.accent_mat(boss.profile)),
                    Transform::from_xyz(0.0, 0.0, 0.4),
                ));
                parent.spawn((
                    Mesh2d(boss_assets.boss_core_mesh.clone()),
                    MeshMaterial2d(boss_assets.pylon_core_mat.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.8),
                ));
            });
    }

    for entity in &pylon_q {
        commands
            .entity(entity)
            .insert((
                Mesh2d(boss_assets.pylon_mesh.clone()),
                MeshMaterial2d(boss_assets.pylon_mat.clone()),
            ))
            .with_children(|parent| {
                parent.spawn((
                    Mesh2d(boss_assets.pylon_core_mesh.clone()),
                    MeshMaterial2d(boss_assets.pylon_core_mat.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.5),
                ));
            });
    }
}

#[allow(clippy::type_complexity)]
pub fn animate_boss_and_pylons_and_hit_flash(
    mut commands: Commands,
    time: Res<Time>,
    vector_assets: Res<VectorAssets>,
    boss_assets: Res<BossVectorAssets>,
    mut boss_q: Query<(
        Entity,
        &Boss,
        &mut MeshMaterial2d<ColorMaterial>,
        &StatusEffects,
        Option<&mut HitFlash>,
    )>,
    mut ring_q: Query<&mut Transform, (With<BossInnerRing>, Without<BossShieldPylon>)>,
    mut pylon_q: Query<
        (
            Entity,
            &mut MeshMaterial2d<ColorMaterial>,
            &mut Transform,
            Option<&mut HitFlash>,
        ),
        (With<BossShieldPylon>, Without<Boss>),
    >,
) {
    let dt = time.delta_secs();
    let elapsed = time.elapsed_secs();

    for mut tf in &mut ring_q {
        tf.rotate_z(1.2 * dt);
    }

    for (entity, boss, mut mat_handle, status, hit_flash) in &mut boss_q {
        let mut is_flashing = false;
        if let Some(mut flash) = hit_flash {
            flash.0 -= dt;
            if flash.0 <= 0.0 {
                commands.entity(entity).remove::<HitFlash>();
            } else {
                is_flashing = true;
            }
        }

        let desired = if is_flashing {
            vector_assets.hit_flash_mat.clone()
        } else if boss.is_invulnerable() {
            boss_assets.invulnerable_hull_mat.clone()
        } else if status
            .active
            .iter()
            .any(|e| e.kind == StatusEffectKind::Chill && e.remaining_ms > 0.0)
        {
            vector_assets.chilled_mat.clone()
        } else if status
            .active
            .iter()
            .any(|e| e.kind == StatusEffectKind::Corrode && e.remaining_ms > 0.0)
        {
            vector_assets.corroded_mat.clone()
        } else if boss.phase == BossPhase::Phase3Overdrive && (elapsed * 6.0).sin() > 0.2 {
            boss_assets.overdrive_hull_mat.clone()
        } else {
            boss_assets.hull_mat(boss.profile)
        };

        if mat_handle.0 != desired {
            mat_handle.0 = desired;
        }
    }

    for (entity, mut mat_handle, mut tf, hit_flash) in &mut pylon_q {
        tf.rotate_z(-2.4 * dt);
        let mut is_flashing = false;
        if let Some(mut flash) = hit_flash {
            flash.0 -= dt;
            if flash.0 <= 0.0 {
                commands.entity(entity).remove::<HitFlash>();
            } else {
                is_flashing = true;
            }
        }
        let desired = if is_flashing {
            vector_assets.hit_flash_mat.clone()
        } else {
            boss_assets.pylon_mat.clone()
        };
        if mat_handle.0 != desired {
            mat_handle.0 = desired;
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn draw_boss_and_telegraph_gizmos(
    time: Res<Time>,
    mut gizmos: Gizmos,
    camera_q: Query<(&Transform, &Projection), With<Camera2d>>,
    lunge_q: Query<(&Position2D, &SwarmerLunge), With<Alien>>,
    barrage_q: Query<(&Position2D, &JuggernautBarrage), With<Alien>>,
    boss_q: Query<(
        &Boss,
        &Position2D,
        &Health,
        &Shield,
        Option<&BossSweepingBeam>,
    )>,
    pylon_q: Query<(&BossShieldPylon, &Position2D, &Health, &Shield)>,
) {
    let t = time.elapsed_secs();
    let visible = camera_q.single().ok().map(|(tf, proj)| {
        let center = tf.translation.truncate();
        if let Projection::Orthographic(ortho) = proj
            && ortho.area.width() > 1.0
            && ortho.area.height() > 1.0
        {
            (
                center + ortho.area.min - Vec2::splat(CULL_MARGIN_PX),
                center + ortho.area.max + Vec2::splat(CULL_MARGIN_PX),
            )
        } else {
            (
                center - Vec2::new(1600.0, 1100.0),
                center + Vec2::new(1600.0, 1100.0),
            )
        }
    });
    let in_view = |p: Vec2| {
        visible
            .is_none_or(|(min, max)| p.x >= min.x && p.x <= max.x && p.y >= min.y && p.y <= max.y)
    };

    // 1. Swarmer Lunge Telegraph (bright orange line & charge halo)
    let orange_pulse = 0.65 + 0.35 * (t * 24.0).sin().abs();
    for (pos, lunge) in &lunge_q {
        if !in_view(pos.0) && !in_view(lunge.target_pos) {
            continue;
        }
        if lunge.telegraph_timer > 0.0 {
            let dir = Vec2::new(lunge.lunge_angle.cos(), lunge.lunge_angle.sin());
            gizmos.line_2d(
                pos.0,
                pos.0 + dir * 240.0,
                Color::srgba(3.4, 1.35 * orange_pulse, 0.15, 0.92),
            );
            gizmos.circle_2d(
                Isometry2d::from_translation(pos.0),
                26.0 + 6.0 * orange_pulse,
                Color::srgba(3.4, 1.4, 0.2, 0.85),
            );
        } else if lunge.lunge_timer > 0.0 {
            let back = Vec2::new(-lunge.lunge_angle.cos(), -lunge.lunge_angle.sin());
            gizmos.line_2d(
                pos.0,
                pos.0 + back * 54.0,
                Color::srgba(3.6, 1.7, 0.25, 0.95),
            );
        }
    }

    // 2. Juggernaut 5-Bolt Heavy Barrage Cone Telegraph
    for (pos, barrage) in &barrage_q {
        if barrage.telegraph_timer <= 0.0 || !in_view(pos.0) {
            continue;
        }
        let pulse = 0.6 + 0.4 * (t * 20.0).sin().abs();
        gizmos.circle_2d(
            Isometry2d::from_translation(pos.0),
            52.0 + 8.0 * pulse,
            Color::srgba(3.4, 0.75, 0.25, 0.85),
        );
        for i in 0..JUGGERNAUT_BARRAGE_BOLT_COUNT {
            let angle = calculate_spread_angle(
                barrage.aim_angle,
                i,
                JUGGERNAUT_BARRAGE_BOLT_COUNT,
                JUGGERNAUT_BARRAGE_SPREAD_RAD,
            );
            let dir = Vec2::new(angle.cos(), angle.sin());
            gizmos.line_2d(
                pos.0 + dir * 32.0,
                pos.0 + dir * 480.0,
                Color::srgba(3.2, 0.65, 0.20, 0.55 * pulse),
            );
        }
    }

    // 3. Boss Barrier, Overdrive Aura, World-Space Bars & Sweeping Beam
    for (boss, pos, hp, sh, beam_opt) in &boss_q {
        let prof = boss_profile(boss.profile);
        let vis = in_view(pos.0);
        if vis {
            draw_wide_status_bars(&mut gizmos, pos.0, prof.hit_radius + 22.0, hp, sh);
            if boss.is_invulnerable() {
                let shield_pulse = 1.0 + 0.06 * (t * 6.0).sin();
                gizmos.circle_2d(
                    Isometry2d::from_translation(pos.0),
                    (prof.hit_radius + 18.0) * shield_pulse,
                    Color::srgba(2.8, 2.4, 0.55, 0.92),
                );
                gizmos.circle_2d(
                    Isometry2d::from_translation(pos.0),
                    (prof.hit_radius + 25.0) * shield_pulse,
                    Color::srgba(0.45, 2.8, 3.4, 0.65),
                );
            } else if boss.phase == BossPhase::Phase3Overdrive {
                let pulse = 1.0 + 0.08 * (t * 9.0).sin();
                gizmos.circle_2d(
                    Isometry2d::from_translation(pos.0),
                    (prof.hit_radius + 15.0) * pulse,
                    Color::srgba(3.4, 0.35, 0.85, 0.78),
                );
            }
        }

        if let Some(beam) = beam_opt {
            let edge_a = beam.start_angle;
            let edge_b = calculate_sweeping_beam_angle(
                beam.start_angle,
                BOSS_BEAM_ARC_RAD,
                beam.sweep_direction,
                1.0,
            );
            let dir_a = Vec2::new(edge_a.cos(), edge_a.sin());
            let dir_b = Vec2::new(edge_b.cos(), edge_b.sin());
            let guide_color = Color::srgba(3.2, 0.55, 0.25, 0.42);
            gizmos.line_2d(pos.0, pos.0 + dir_a * prof.beam_range, guide_color);
            gizmos.line_2d(pos.0, pos.0 + dir_b * prof.beam_range, guide_color);

            if beam.telegraph_timer > 0.0 {
                let warn_pulse = 0.5 + 0.5 * (t * 22.0).sin().abs();
                gizmos.line_2d(
                    pos.0,
                    pos.0 + dir_a * prof.beam_range,
                    Color::srgba(3.6, 0.35, 0.25, 0.92 * warn_pulse),
                );
                gizmos.circle_2d(
                    Isometry2d::from_translation(pos.0),
                    prof.hit_radius + 12.0 + 10.0 * warn_pulse,
                    Color::srgba(3.4, 0.85, 0.25, 0.88),
                );
            } else {
                let progress = (beam.sweep_elapsed / BOSS_BEAM_SWEEP_SECS).clamp(0.0, 1.0);
                let active_angle = calculate_sweeping_beam_angle(
                    beam.start_angle,
                    BOSS_BEAM_ARC_RAD,
                    beam.sweep_direction,
                    progress,
                );
                let dir = Vec2::new(active_angle.cos(), active_angle.sin());
                let perp = Vec2::new(-dir.y, dir.x);
                let start = pos.0 + dir * prof.hit_radius;
                let end = pos.0 + dir * prof.beam_range;

                gizmos.line_2d(start, end, Color::srgb(3.8, 3.2, 2.2));
                for sign in [-1.0_f32, 1.0_f32] {
                    let off = perp * (BOSS_BEAM_HALF_WIDTH * 0.65 * sign);
                    gizmos.line_2d(start + off, end + off, Color::srgba(3.4, 0.55, 0.25, 0.88));
                }
                gizmos.circle_2d(
                    Isometry2d::from_translation(end),
                    24.0,
                    Color::srgba(3.6, 1.4, 0.35, 0.85),
                );
            }
        }
    }

    // 4. Orbiting Shield Pylons & Boss Energy Tethers
    for (pylon, pylon_pos, hp, sh) in &pylon_q {
        if let Ok((_, boss_pos, ..)) = boss_q.get(pylon.boss_entity)
            && (in_view(pylon_pos.0) || in_view(boss_pos.0))
        {
            let tether_pulse = 0.65 + 0.35 * (t * 8.0 + pylon.pylon_index as f32).sin();
            gizmos.line_2d(
                pylon_pos.0,
                boss_pos.0,
                Color::srgba(0.35, 2.8 * tether_pulse, 3.4, 0.90),
            );
            gizmos.line_2d(
                pylon_pos.0,
                boss_pos.0,
                Color::srgba(2.8, 2.4, 0.55, 0.45 * tether_pulse),
            );
        }
        if in_view(pylon_pos.0) {
            draw_wide_status_bars(&mut gizmos, pylon_pos.0, 34.0, hp, sh);
        }
    }
}

fn draw_wide_status_bars(
    gizmos: &mut Gizmos,
    origin: Vec2,
    y_offset: f32,
    health: &Health,
    shield: &Shield,
) {
    const BAR_WIDTH: f32 = 76.0;
    let half_w = BAR_WIDTH * 0.5;
    let hp_y = origin.y + y_offset;
    let sh_y = hp_y + 7.0;

    let hp_ratio = if health.max > 0.0 {
        (health.current / health.max).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let sh_ratio = if shield.max > 0.0 {
        (shield.current / shield.max).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let bg = Color::srgba(0.08, 0.08, 0.12, 0.85);
    gizmos.line_2d(
        Vec2::new(origin.x - half_w, hp_y),
        Vec2::new(origin.x + half_w, hp_y),
        bg,
    );
    if hp_ratio > 0.0 {
        gizmos.line_2d(
            Vec2::new(origin.x - half_w, hp_y),
            Vec2::new(origin.x - half_w + BAR_WIDTH * hp_ratio, hp_y),
            Color::srgb(2.6, 0.35, 0.35),
        );
    }

    gizmos.line_2d(
        Vec2::new(origin.x - half_w, sh_y),
        Vec2::new(origin.x + half_w, sh_y),
        bg,
    );
    if sh_ratio > 0.0 {
        gizmos.line_2d(
            Vec2::new(origin.x - half_w, sh_y),
            Vec2::new(origin.x - half_w + BAR_WIDTH * sh_ratio, sh_y),
            Color::srgb(0.35, 1.9, 3.0),
        );
    }
}
