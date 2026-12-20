//! Animated Fresnel honeycomb energy shields (`HexShieldMaterial`) with O(1) pooled batching
//! and localized directional impact flares for hero/capital entities.

use bevy::asset::{AssetPath, embedded_asset, embedded_path};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use bevy::sprite_render::{AlphaMode2d, Material2d, Material2dPlugin};
use domain::fleet::FleetUnitKind;
use domain::models::AlienType;
use domain::settings::ShieldShaderMode;
use sim::{
    Alien, AlienDefenseTurret, AlienHitMessage, Boss, BossShieldPylon, Combatant, DefenseTurret,
    FleetUnit, MiningHub, Player, PlayerHitMessage, Position2D, Shield, SimPaused, StrongholdCore,
    StrongholdShieldPylon, WarpCore,
};

use crate::settings::AppSettings;

const INTERACTIVE_POOL_SIZE: usize = 8;
const FLARE_DECAY_PER_SEC: f32 = 3.8;
const SHIELD_MARGIN_PX: f32 = 14.0;

/// 16-byte-aligned uniforms for `hex_shield.wgsl`.
#[derive(ShaderType, Debug, Clone, Copy, PartialEq)]
pub struct HexShieldUniforms {
    /// `x = elapsed_secs`, `y = shield_ratio (0..1)`, `z = hit_flare (0..1)`, `w = hex_scale`.
    pub time_and_params: Vec4,
    /// `xy = normalized impact direction in local entity space`, `z = fresnel_power`, `w = base_alpha`.
    pub hit_dir_and_style: Vec4,
    pub shield_color: Vec4,
}

/// Custom embedded WGSL translucent Fresnel hex-grid shield material.
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct HexShieldMaterial {
    #[uniform(0)]
    pub uniforms: HexShieldUniforms,
}

impl Material2d for HexShieldMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("hex_shield.wgsl")).with_source("embedded"),
        )
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }
}

/// Shared palette slot assigned to a shielded entity before optional interactive-pool promotion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShieldPaletteKind {
    AlliedUnit,
    Aegis,
    EnemyUnit,
    Structure,
}

/// Visual styling parameters for a [`HexShieldBubble`].
#[derive(Debug, Clone, Copy)]
pub struct ShieldBubbleStyle {
    pub color: [f32; 3],
    pub hex_scale: f32,
    pub fresnel_power: f32,
    pub base_alpha: f32,
    pub palette: ShieldPaletteKind,
}

/// Classifies a shielded entity's palette and visual style (shared by spawning and unit tests).
#[must_use]
pub const fn classify_shield_style(
    is_player: bool,
    is_warp_core: bool,
    is_boss_or_core: bool,
    alien_type: Option<AlienType>,
    is_enemy_structure_or_pylon: bool,
    fleet_kind: Option<FleetUnitKind>,
    is_allied_structure: bool,
) -> ShieldBubbleStyle {
    if is_player {
        ShieldBubbleStyle {
            color: [0.35, 1.95, 2.85],
            hex_scale: 7.2,
            fresnel_power: 2.3,
            base_alpha: 0.48,
            palette: ShieldPaletteKind::AlliedUnit,
        }
    } else if is_warp_core {
        ShieldBubbleStyle {
            color: [0.40, 2.15, 2.90],
            hex_scale: 8.0,
            fresnel_power: 2.2,
            base_alpha: 0.48,
            palette: ShieldPaletteKind::Structure,
        }
    } else if is_boss_or_core {
        ShieldBubbleStyle {
            color: [2.50, 0.55, 1.20],
            hex_scale: 8.4,
            fresnel_power: 2.1,
            base_alpha: 0.52,
            palette: ShieldPaletteKind::EnemyUnit,
        }
    } else if let Some(at) = alien_type {
        let palette = if matches!(at, AlienType::AegisWeaver) {
            ShieldPaletteKind::Aegis
        } else {
            ShieldPaletteKind::EnemyUnit
        };
        ShieldBubbleStyle {
            color: [2.35, 0.42, 1.15],
            hex_scale: 6.8,
            fresnel_power: 2.5,
            base_alpha: 0.40,
            palette,
        }
    } else if is_enemy_structure_or_pylon {
        ShieldBubbleStyle {
            color: [2.35, 0.42, 1.15],
            hex_scale: 7.0,
            fresnel_power: 2.4,
            base_alpha: 0.44,
            palette: ShieldPaletteKind::EnemyUnit,
        }
    } else if matches!(fleet_kind, Some(FleetUnitKind::AegisSupportDrone)) {
        ShieldBubbleStyle {
            color: [0.25, 2.10, 1.85],
            hex_scale: 6.2,
            fresnel_power: 2.3,
            base_alpha: 0.46,
            palette: ShieldPaletteKind::Aegis,
        }
    } else if is_allied_structure {
        ShieldBubbleStyle {
            color: [0.45, 1.60, 2.30],
            hex_scale: 7.2,
            fresnel_power: 2.4,
            base_alpha: 0.42,
            palette: ShieldPaletteKind::Structure,
        }
    } else {
        ShieldBubbleStyle {
            color: [0.30, 1.65, 2.45],
            hex_scale: 6.5,
            fresnel_power: 2.5,
            base_alpha: 0.42,
            palette: ShieldPaletteKind::AlliedUnit,
        }
    }
}

/// Transforms a world-space incoming impact direction into a target entity's local Y-up frame.
#[must_use]
pub fn world_dir_to_local_impact_dir(world_dir: Vec2, target_rotation: Quat) -> Vec2 {
    let norm = world_dir.normalize_or(Vec2::X);
    let local = (target_rotation.inverse() * norm.extend(0.0)).truncate();
    local.normalize_or(Vec2::X)
}

/// Marker on parent entities that have already been given a [`HexShieldBubble`].
#[derive(Component)]
pub struct HasHexShield;

/// Child shield bubble entity attached under a shielded ship, boss, or structure.
#[derive(Component)]
pub struct HexShieldBubble {
    pub is_hero: bool,
    pub is_capital_or_player: bool,
    pub interactive_slot: Option<usize>,
    pub base_radius: f32,
    pub style: ShieldBubbleStyle,
    pub normal_mat: Handle<HexShieldMaterial>,
}

/// Pre-allocated shared palette materials and fixed 8-slot interactive hero/capital pool.
#[derive(Resource)]
pub struct HexShieldAssets {
    pub quad_mesh: Handle<Mesh>,
    pub allied_unit_mat: Handle<HexShieldMaterial>,
    pub aegis_mat: Handle<HexShieldMaterial>,
    pub enemy_unit_mat: Handle<HexShieldMaterial>,
    pub structure_mat: Handle<HexShieldMaterial>,
    pub barrier_mat: Handle<HexShieldMaterial>,

    pub interactive_slots: [Handle<HexShieldMaterial>; INTERACTIVE_POOL_SIZE],
    pub slot_owners: [Option<Entity>; INTERACTIVE_POOL_SIZE],
    pub flare_timer: [f32; INTERACTIVE_POOL_SIZE],
    pub hit_dir: [Vec2; INTERACTIVE_POOL_SIZE],
}

impl HexShieldAssets {
    fn shared_handles(&self) -> [&Handle<HexShieldMaterial>; 5] {
        [
            &self.allied_unit_mat,
            &self.aegis_mat,
            &self.enemy_unit_mat,
            &self.structure_mat,
            &self.barrier_mat,
        ]
    }

    fn palette_handle(&self, palette: ShieldPaletteKind) -> Handle<HexShieldMaterial> {
        match palette {
            ShieldPaletteKind::AlliedUnit => self.allied_unit_mat.clone(),
            ShieldPaletteKind::Aegis => self.aegis_mat.clone(),
            ShieldPaletteKind::EnemyUnit => self.enemy_unit_mat.clone(),
            ShieldPaletteKind::Structure => self.structure_mat.clone(),
        }
    }

    pub fn claim_interactive_slot(&mut self, owner: Entity) -> Option<usize> {
        let slot = self.slot_owners.iter().position(Option::is_none)?;
        self.slot_owners[slot] = Some(owner);
        self.flare_timer[slot] = 0.0;
        self.hit_dir[slot] = Vec2::X;
        Some(slot)
    }

    pub fn release_interactive_slot(
        &mut self,
        slot: usize,
        materials: &mut Assets<HexShieldMaterial>,
    ) {
        if slot >= INTERACTIVE_POOL_SIZE {
            return;
        }
        self.slot_owners[slot] = None;
        self.flare_timer[slot] = 0.0;
        self.hit_dir[slot] = Vec2::X;
        if let Some(mut mat) = materials.get_mut(&self.interactive_slots[slot]) {
            mat.uniforms.time_and_params.z = 0.0;
            mat.uniforms.hit_dir_and_style.x = 1.0;
            mat.uniforms.hit_dir_and_style.y = 0.0;
        }
    }

    fn configure_claimed_slot(
        &self,
        slot: usize,
        style: ShieldBubbleStyle,
        materials: &mut Assets<HexShieldMaterial>,
    ) -> Handle<HexShieldMaterial> {
        let handle = self.interactive_slots[slot].clone();
        if let Some(mut mat) = materials.get_mut(&handle) {
            mat.uniforms.time_and_params.z = 0.0;
            mat.uniforms.time_and_params.w = style.hex_scale;
            mat.uniforms.hit_dir_and_style.x = 1.0;
            mat.uniforms.hit_dir_and_style.y = 0.0;
            mat.uniforms.hit_dir_and_style.z = style.fresnel_power;
            mat.uniforms.hit_dir_and_style.w = style.base_alpha;
            mat.uniforms.shield_color =
                Vec4::new(style.color[0], style.color[1], style.color[2], 1.0);
        }
        handle
    }

    fn slot_for_owner(&self, owner: Entity) -> Option<usize> {
        self.slot_owners
            .iter()
            .position(|entry| *entry == Some(owner))
    }

    pub(crate) fn clear_all_flares(&mut self, materials: &mut Assets<HexShieldMaterial>) {
        for slot in 0..INTERACTIVE_POOL_SIZE {
            self.flare_timer[slot] = 0.0;
            self.hit_dir[slot] = Vec2::X;
            if let Some(mut mat) = materials.get_mut(&self.interactive_slots[slot]) {
                mat.uniforms.time_and_params.z = 0.0;
                mat.uniforms.hit_dir_and_style.x = 1.0;
                mat.uniforms.hit_dir_and_style.y = 0.0;
            }
        }
    }
}

/// Pure visibility rule shared by spawn initialization, live syncing, and unit tests.
#[must_use]
pub const fn should_show_hex_shield(
    mode: ShieldShaderMode,
    is_capital_or_player: bool,
    shield_current: f32,
    barrier_active: bool,
) -> bool {
    let active = shield_current > 0.5 || barrier_active;
    match mode {
        ShieldShaderMode::Off => false,
        ShieldShaderMode::CapitalsAndPlayer => is_capital_or_player && active,
        ShieldShaderMode::All => active,
    }
}

fn make_shield_material(
    color: [f32; 3],
    hex_scale: f32,
    fresnel_power: f32,
    base_alpha: f32,
) -> HexShieldMaterial {
    HexShieldMaterial {
        uniforms: HexShieldUniforms {
            time_and_params: Vec4::new(0.0, 1.0, 0.0, hex_scale),
            hit_dir_and_style: Vec4::new(1.0, 0.0, fresnel_power, base_alpha),
            shield_color: Vec4::new(color[0], color[1], color[2], 1.0),
        },
    }
}

pub(super) fn register_hex_shield_shader(app: &mut App) {
    embedded_asset!(app, "hex_shield.wgsl");
    app.add_plugins(Material2dPlugin::<HexShieldMaterial>::default());
}

pub fn init_hex_shield_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<HexShieldMaterial>>,
) {
    let interactive_slots = std::array::from_fn(|_| {
        materials.add(make_shield_material([0.35, 1.9, 2.8], 7.0, 2.4, 0.48))
    });
    commands.insert_resource(HexShieldAssets {
        quad_mesh: meshes.add(Rectangle::new(1.0, 1.0)),
        allied_unit_mat: materials.add(make_shield_material([0.30, 1.65, 2.45], 6.5, 2.5, 0.42)),
        aegis_mat: materials.add(make_shield_material([0.25, 2.10, 1.85], 6.2, 2.3, 0.46)),
        enemy_unit_mat: materials.add(make_shield_material([2.35, 0.42, 1.15], 6.8, 2.5, 0.40)),
        structure_mat: materials.add(make_shield_material([0.45, 1.60, 2.30], 7.2, 2.4, 0.42)),
        barrier_mat: materials.add(make_shield_material([2.40, 2.05, 0.55], 8.2, 2.0, 0.62)),
        interactive_slots,
        slot_owners: [None; INTERACTIVE_POOL_SIZE],
        flare_timer: [0.0; INTERACTIVE_POOL_SIZE],
        hit_dir: [Vec2::X; INTERACTIVE_POOL_SIZE],
    });
}

/// Reclaims interactive slots whose bubble or parent owner no longer exists before any new claims.
pub fn reclaim_hex_shield_slots_system(
    mut assets: ResMut<HexShieldAssets>,
    mut materials: ResMut<Assets<HexShieldMaterial>>,
    owners_q: Query<(), With<Shield>>,
    bubbles_q: Query<(&ChildOf, &HexShieldBubble)>,
) {
    let mut active_slots = [false; INTERACTIVE_POOL_SIZE];
    for (child_of, bubble) in &bubbles_q {
        if let Some(slot) = bubble.interactive_slot
            && slot < INTERACTIVE_POOL_SIZE
            && assets.slot_owners[slot] == Some(child_of.parent())
            && owners_q.get(child_of.parent()).is_ok()
        {
            active_slots[slot] = true;
        }
    }
    for (slot, &is_active) in active_slots.iter().enumerate() {
        if !is_active && assets.slot_owners[slot].is_some() {
            assets.release_interactive_slot(slot, &mut materials);
        }
    }
}

type EnemyPylonTuple<'w> = (
    Option<&'w BossShieldPylon>,
    Option<&'w StrongholdShieldPylon>,
    Option<&'w AlienDefenseTurret>,
);

type ShieldedSpawnQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Shield,
        Option<&'static Combatant>,
        Option<&'static Player>,
        Option<&'static Boss>,
        Option<&'static StrongholdCore>,
        Option<&'static WarpCore>,
        Option<&'static Alien>,
        Option<&'static FleetUnit>,
        Option<&'static MiningHub>,
        Option<&'static DefenseTurret>,
        EnemyPylonTuple<'static>,
    ),
    Without<HasHexShield>,
>;

pub fn attach_hex_shields_system(
    mut commands: Commands,
    settings: Res<AppSettings>,
    mut assets: ResMut<HexShieldAssets>,
    mut materials: ResMut<Assets<HexShieldMaterial>>,
    q: ShieldedSpawnQuery<'_, '_>,
) {
    let mode = settings.graphics.shield_shaders;

    for (
        entity,
        shield,
        combatant,
        player,
        boss,
        core,
        warp_core,
        alien,
        fleet,
        hub,
        turret,
        (boss_pylon, sh_pylon, alien_turret),
    ) in &q
    {
        if shield.max <= 0.0 && boss.is_none() && core.is_none() {
            continue;
        }
        commands.entity(entity).insert(HasHexShield);

        let is_hero = player.is_some() || boss.is_some() || core.is_some() || warp_core.is_some();
        let is_capital_or_player = is_hero
            || hub.is_some()
            || alien.is_some_and(|a| {
                matches!(a.alien_type, AlienType::Juggernaut | AlienType::HiveCarrier)
            })
            || fleet.is_some_and(|f| f.kind == FleetUnitKind::SiegeFrigate)
            || turret.is_some_and(|t| t.kind == domain::defense::TurretKind::ShieldDome);

        let fallback_radius = if boss.is_some() || core.is_some() {
            72.0
        } else if warp_core.is_some() || hub.is_some() {
            48.0
        } else {
            24.0
        };
        let base_radius = combatant.map_or(fallback_radius, |c| c.hit_radius + SHIELD_MARGIN_PX);

        let style = classify_shield_style(
            player.is_some(),
            warp_core.is_some(),
            boss.is_some() || core.is_some(),
            alien.map(|a| a.alien_type),
            boss_pylon.is_some() || sh_pylon.is_some() || alien_turret.is_some(),
            fleet.map(|f| f.kind),
            hub.is_some() || turret.is_some(),
        );
        let shared_mat = assets.palette_handle(style.palette);

        let (interactive_slot, normal_mat) =
            if is_hero && let Some(slot) = assets.claim_interactive_slot(entity) {
                let handle = assets.configure_claimed_slot(slot, style, &mut materials);
                (Some(slot), handle)
            } else {
                (None, shared_mat)
            };

        let barrier_active =
            boss.is_some_and(Boss::is_invulnerable) || core.is_some_and(|c| c.barrier_active);
        let initial_mat = if barrier_active {
            assets.barrier_mat.clone()
        } else {
            normal_mat.clone()
        };
        let vis =
            if should_show_hex_shield(mode, is_capital_or_player, shield.current, barrier_active) {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };

        commands.entity(entity).with_children(|parent| {
            parent.spawn((
                HexShieldBubble {
                    is_hero,
                    is_capital_or_player,
                    interactive_slot,
                    base_radius,
                    style,
                    normal_mat,
                },
                Mesh2d(assets.quad_mesh.clone()),
                MeshMaterial2d(initial_mat),
                Transform::from_xyz(0.0, 0.0, 1.6).with_scale(Vec3::splat(base_radius * 2.0)),
                vis,
            ));
        });
    }
}

pub fn trigger_hex_shield_flares_system(
    mut assets: ResMut<HexShieldAssets>,
    player_q: Query<(Entity, &Position2D, &Transform), With<Player>>,
    target_tf_q: Query<(&Position2D, &Transform), Without<Player>>,
    mut player_hits: MessageReader<PlayerHitMessage>,
    mut alien_hits: MessageReader<AlienHitMessage>,
) {
    let player_info = player_q
        .single()
        .ok()
        .map(|(e, p, tf)| (e, p.0, tf.rotation));
    for msg in player_hits.read() {
        if msg.shield_damage <= 0.0 {
            continue;
        }
        if let Some((player_entity, player_pos, player_rot)) = player_info
            && let Some(slot) = assets.slot_for_owner(player_entity)
        {
            let world_dir = msg
                .hit_origin
                .map(|o| o - player_pos)
                .filter(|v| v.length_squared() > 1e-4)
                .or_else(|| {
                    let d = msg.position - player_pos;
                    (d.length_squared() > 1e-4).then_some(d)
                })
                .unwrap_or(Vec2::X);
            assets.flare_timer[slot] = 1.0;
            assets.hit_dir[slot] = world_dir_to_local_impact_dir(world_dir, player_rot);
        }
    }

    for msg in alien_hits.read() {
        if msg.shield_damage <= 0.0 {
            continue;
        }
        if let Some(slot) = assets.slot_for_owner(msg.alien_entity) {
            let (target_pos, target_rot) = target_tf_q
                .get(msg.alien_entity)
                .ok()
                .map_or((msg.position, Quat::IDENTITY), |(p, tf)| (p.0, tf.rotation));
            let world_dir = msg
                .hit_origin
                .map(|o| o - target_pos)
                .filter(|v| v.length_squared() > 1e-4)
                .or_else(|| {
                    let d = msg.position - target_pos;
                    (d.length_squared() > 1e-4).then_some(d)
                })
                .or_else(|| {
                    player_info
                        .map(|(_, p_pos, _)| p_pos - target_pos)
                        .filter(|v| v.length_squared() > 1e-4)
                })
                .unwrap_or(Vec2::X);
            assets.flare_timer[slot] = 1.0;
            assets.hit_dir[slot] = world_dir_to_local_impact_dir(world_dir, target_rot);
        }
    }
}

type BubbleSyncQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static ChildOf,
        &'static mut HexShieldBubble,
        &'static mut Visibility,
        &'static mut Transform,
        &'static mut MeshMaterial2d<HexShieldMaterial>,
    ),
>;

type ParentShieldStateQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static Shield,
        &'static Transform,
        Option<&'static Combatant>,
        Option<&'static Boss>,
        Option<&'static StrongholdCore>,
    ),
    Without<HexShieldBubble>,
>;

#[derive(SystemParam)]
pub struct HexShieldSyncResources<'w> {
    time: Res<'w, Time>,
    paused: Res<'w, SimPaused>,
    settings: Res<'w, AppSettings>,
    assets: ResMut<'w, HexShieldAssets>,
    materials: ResMut<'w, Assets<HexShieldMaterial>>,
}

pub fn sync_hex_shields_system(
    mut res: HexShieldSyncResources,
    parent_q: ParentShieldStateQuery<'_, '_>,
    mut bubbles_q: BubbleSyncQuery<'_, '_>,
) {
    let dt = res.time.delta_secs();
    let playing = !res.paused.0;
    let mode = res.settings.graphics.shield_shaders;
    let shader_active = mode != ShieldShaderMode::Off;

    // Advance shared palette and interactive slot timers once per frame only while active & playing.
    if playing && shader_active {
        for handle in res.assets.shared_handles() {
            if let Some(mut mat) = res.materials.get_mut(handle) {
                mat.uniforms.time_and_params.x += dt;
            }
        }
        for slot in 0..INTERACTIVE_POOL_SIZE {
            if res.assets.slot_owners[slot].is_some() {
                res.assets.flare_timer[slot] =
                    (res.assets.flare_timer[slot] - dt * FLARE_DECAY_PER_SEC).max(0.0);
                let flare = res.assets.flare_timer[slot];
                let hit_dir = res.assets.hit_dir[slot];
                let handle = &res.assets.interactive_slots[slot];
                if let Some(mut mat) = res.materials.get_mut(handle) {
                    mat.uniforms.time_and_params.x += dt;
                    mat.uniforms.time_and_params.z = flare;
                    mat.uniforms.hit_dir_and_style.x = hit_dir.x;
                    mat.uniforms.hit_dir_and_style.y = hit_dir.y;
                }
            }
        }
    }

    for (child_of, mut bubble, mut vis, mut tf, mut mat_handle) in &mut bubbles_q {
        let Ok((shield, parent_tf, combatant_opt, boss_opt, core_opt)) =
            parent_q.get(child_of.parent())
        else {
            continue;
        };

        // Promote hero bubbles that initially fell back to shared material once a pool slot frees up.
        if bubble.is_hero
            && bubble.interactive_slot.is_none()
            && let Some(slot) = res.assets.claim_interactive_slot(child_of.parent())
        {
            let handle = res
                .assets
                .configure_claimed_slot(slot, bubble.style, &mut res.materials);
            bubble.interactive_slot = Some(slot);
            bubble.normal_mat = handle;
        }

        let barrier_active = boss_opt.is_some_and(Boss::is_invulnerable)
            || core_opt.is_some_and(|c| c.barrier_active);

        if shader_active && let Some(slot) = bubble.interactive_slot {
            let ratio = if barrier_active {
                1.0
            } else if shield.max > 0.0 {
                (shield.current / shield.max).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let handle = &res.assets.interactive_slots[slot];
            let needs_ratio_update = res
                .materials
                .get(handle)
                .is_some_and(|m| (m.uniforms.time_and_params.y - ratio).abs() > 1e-4);
            if needs_ratio_update && let Some(mut mat) = res.materials.get_mut(handle) {
                mat.uniforms.time_and_params.y = ratio;
            }
        }

        // Sync bubble radius when player swaps hulls and counter-scale parent wing-banking Y squash.
        if let Some(combatant) = combatant_opt {
            let desired_radius = combatant.hit_radius + SHIELD_MARGIN_PX;
            if (bubble.base_radius - desired_radius).abs() > 0.5 {
                bubble.base_radius = desired_radius;
            }
        }
        let diameter = bubble.base_radius * 2.0;
        let parent_scale_y = parent_tf.scale.y.abs().max(0.1);
        let desired_scale = Vec3::new(diameter, diameter / parent_scale_y, 1.0);
        if tf.scale.distance_squared(desired_scale) > 1e-4 {
            tf.scale = desired_scale;
        }

        let desired_vis = if should_show_hex_shield(
            mode,
            bubble.is_capital_or_player,
            shield.current,
            barrier_active,
        ) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *vis != desired_vis {
            *vis = desired_vis;
        }

        let desired_mat = if barrier_active {
            &res.assets.barrier_mat
        } else {
            &bubble.normal_mat
        };
        if mat_handle.0 != *desired_mat {
            mat_handle.0 = desired_mat.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_shield_uniforms_are_16_byte_aligned_and_shader_exists() {
        assert_eq!(std::mem::size_of::<HexShieldUniforms>() % 16, 0);
        let wgsl = include_str!("hex_shield.wgsl");
        assert!(!wgsl.is_empty());
        assert!(wgsl.contains("@fragment"));
    }

    #[test]
    fn all_embedded_wgsl_shaders_avoid_negative_base_pow_and_reversed_smoothstep() {
        let shaders = [
            ("hex_shield.wgsl", include_str!("hex_shield.wgsl")),
            ("plasma_core.wgsl", include_str!("plasma_core.wgsl")),
            ("nebula_backdrop.wgsl", include_str!("nebula_backdrop.wgsl")),
            ("hull_tint.wgsl", include_str!("hull_tint.wgsl")),
        ];
        for (name, wgsl) in shaders {
            assert!(
                !wgsl.contains("pow(("),
                "{name}: found negative-base Gaussian `pow((` pattern"
            );
            assert!(
                !wgsl.contains("smoothstep(1.0,"),
                "{name}: found reversed `smoothstep(1.0, ...)` UB call"
            );
        }
    }

    #[test]
    fn hex_shield_slot_release_and_reclaim_resets_hit_flare_and_direction() {
        let mut materials = Assets::<HexShieldMaterial>::default();
        let interactive_slots = std::array::from_fn(|_| {
            materials.add(make_shield_material([0.35, 1.9, 2.8], 7.0, 2.4, 0.48))
        });
        let mut assets = HexShieldAssets {
            quad_mesh: Handle::default(),
            allied_unit_mat: materials.add(make_shield_material(
                [0.30, 1.65, 2.45],
                6.5,
                2.5,
                0.42,
            )),
            aegis_mat: materials.add(make_shield_material([0.25, 2.10, 1.85], 6.2, 2.3, 0.46)),
            enemy_unit_mat: materials.add(make_shield_material([2.35, 0.42, 1.15], 6.8, 2.5, 0.40)),
            structure_mat: materials.add(make_shield_material([0.45, 1.60, 2.30], 7.2, 2.4, 0.42)),
            barrier_mat: materials.add(make_shield_material([2.40, 2.05, 0.55], 8.2, 2.0, 0.62)),
            interactive_slots,
            slot_owners: [None; INTERACTIVE_POOL_SIZE],
            flare_timer: [0.0; INTERACTIVE_POOL_SIZE],
            hit_dir: [Vec2::X; INTERACTIVE_POOL_SIZE],
        };

        let owner_a = Entity::from_bits(100);
        let slot = assets.claim_interactive_slot(owner_a).expect("slot 0");
        assets.flare_timer[slot] = 0.95;
        assets.hit_dir[slot] = Vec2::NEG_Y;
        if let Some(mut mat) = materials.get_mut(&assets.interactive_slots[slot]) {
            mat.uniforms.time_and_params.z = 0.95;
            mat.uniforms.hit_dir_and_style.x = 0.0;
            mat.uniforms.hit_dir_and_style.y = -1.0;
        }

        assets.release_interactive_slot(slot, &mut materials);
        assert_eq!(assets.slot_owners[slot], None);
        assert_eq!(assets.flare_timer[slot], 0.0);
        assert_eq!(assets.hit_dir[slot], Vec2::X);
        let released_mat = materials
            .get(&assets.interactive_slots[slot])
            .expect("slot mat");
        assert_eq!(released_mat.uniforms.time_and_params.z, 0.0);
        assert_eq!(released_mat.uniforms.hit_dir_and_style.x, 1.0);
        assert_eq!(released_mat.uniforms.hit_dir_and_style.y, 0.0);

        let owner_b = Entity::from_bits(200);
        let reclaimed = assets
            .claim_interactive_slot(owner_b)
            .expect("reclaim slot 0");
        assert_eq!(reclaimed, slot);
        let style = classify_shield_style(false, false, true, None, false, None, false);
        let _ = assets.configure_claimed_slot(reclaimed, style, &mut materials);
        let reclaimed_mat = materials
            .get(&assets.interactive_slots[reclaimed])
            .expect("reclaimed mat");
        assert_eq!(reclaimed_mat.uniforms.time_and_params.z, 0.0);
        assert_eq!(reclaimed_mat.uniforms.hit_dir_and_style.x, 1.0);
        assert_eq!(reclaimed_mat.uniforms.hit_dir_and_style.y, 0.0);
    }

    #[test]
    fn enemy_boss_pylon_maps_to_enemy_shield_palette() {
        let pylon_style = classify_shield_style(false, false, false, None, true, None, false);
        assert_eq!(pylon_style.palette, ShieldPaletteKind::EnemyUnit);

        let allied_style = classify_shield_style(false, false, false, None, false, None, false);
        assert_eq!(allied_style.palette, ShieldPaletteKind::AlliedUnit);
    }

    #[test]
    fn world_dir_to_local_impact_dir_rotates_by_inverse_heading() {
        // Ship facing +Y (90 deg CCW); world hit from +Y (front) maps to local +X (nose).
        let rot = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let local_front = world_dir_to_local_impact_dir(Vec2::Y, rot);
        assert!((local_front - Vec2::X).length() < 1e-5);

        // World hit from -X (port side of +Y-facing ship) maps to local +Y.
        let local_port = world_dir_to_local_impact_dir(Vec2::NEG_X, rot);
        assert!((local_port - Vec2::Y).length() < 1e-5);
    }

    #[test]
    fn should_show_hex_shield_covers_all_modes_and_states() {
        assert!(!should_show_hex_shield(
            ShieldShaderMode::Off,
            true,
            100.0,
            false
        ));
        assert!(!should_show_hex_shield(
            ShieldShaderMode::Off,
            true,
            0.0,
            true
        ));
        assert!(!should_show_hex_shield(
            ShieldShaderMode::Off,
            false,
            100.0,
            false
        ));

        assert!(should_show_hex_shield(
            ShieldShaderMode::CapitalsAndPlayer,
            true,
            50.0,
            false
        ));
        assert!(!should_show_hex_shield(
            ShieldShaderMode::CapitalsAndPlayer,
            true,
            0.0,
            false
        ));
        assert!(should_show_hex_shield(
            ShieldShaderMode::CapitalsAndPlayer,
            true,
            0.0,
            true
        ));
        assert!(!should_show_hex_shield(
            ShieldShaderMode::CapitalsAndPlayer,
            false,
            50.0,
            false
        ));

        assert!(should_show_hex_shield(
            ShieldShaderMode::All,
            false,
            50.0,
            false
        ));
        assert!(should_show_hex_shield(
            ShieldShaderMode::All,
            true,
            50.0,
            false
        ));
        assert!(!should_show_hex_shield(
            ShieldShaderMode::All,
            false,
            0.0,
            false
        ));
        assert!(should_show_hex_shield(
            ShieldShaderMode::All,
            false,
            0.0,
            true
        ));
    }
}
