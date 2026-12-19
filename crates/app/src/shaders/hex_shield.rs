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
    Alien, AlienHitMessage, Boss, Combatant, DefenseTurret, FleetUnit, MiningHub, Player,
    PlayerHitMessage, Position2D, Shield, SimPaused, StrongholdCore, WarpCore,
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
    /// `xy = normalized impact direction`, `z = fresnel_power`, `w = base_alpha`.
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

/// Marker on parent entities that have already been processed by [`attach_hex_shields_system`].
#[derive(Component)]
pub struct HasHexShield;

/// Child shield bubble entity attached under a shielded ship, boss, or structure.
#[derive(Component)]
pub struct HexShieldBubble {
    pub is_capital_or_player: bool,
    pub interactive_slot: Option<usize>,
    pub base_radius: f32,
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

    fn claim_interactive_slot(&mut self, owner: Entity) -> Option<usize> {
        let slot = self.slot_owners.iter().position(Option::is_none)?;
        self.slot_owners[slot] = Some(owner);
        self.flare_timer[slot] = 0.0;
        self.hit_dir[slot] = Vec2::X;
        Some(slot)
    }

    fn slot_for_owner(&self, owner: Entity) -> Option<usize> {
        self.slot_owners
            .iter()
            .position(|entry| *entry == Some(owner))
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

    for (entity, shield, combatant, player, boss, core, warp_core, alien, fleet, hub, turret) in &q
    {
        commands.entity(entity).insert(HasHexShield);
        if shield.max <= 0.0 && boss.is_none() && core.is_none() {
            continue;
        }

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

        let (color, hex_scale, fresnel_power, base_alpha, shared_mat) = if player.is_some() {
            (
                [0.35, 1.95, 2.85],
                7.2,
                2.3,
                0.48,
                assets.allied_unit_mat.clone(),
            )
        } else if warp_core.is_some() {
            (
                [0.40, 2.15, 2.90],
                8.0,
                2.2,
                0.48,
                assets.structure_mat.clone(),
            )
        } else if boss.is_some() || core.is_some() {
            (
                [2.50, 0.55, 1.20],
                8.4,
                2.1,
                0.52,
                assets.enemy_unit_mat.clone(),
            )
        } else if alien.is_some() {
            let mat = if alien.is_some_and(|a| a.alien_type == AlienType::AegisWeaver) {
                assets.aegis_mat.clone()
            } else {
                assets.enemy_unit_mat.clone()
            };
            ([2.35, 0.42, 1.15], 6.8, 2.5, 0.40, mat)
        } else if fleet.is_some_and(|f| f.kind == FleetUnitKind::AegisSupportDrone) {
            ([0.25, 2.10, 1.85], 6.2, 2.3, 0.46, assets.aegis_mat.clone())
        } else if hub.is_some() || turret.is_some() {
            (
                [0.45, 1.60, 2.30],
                7.2,
                2.4,
                0.42,
                assets.structure_mat.clone(),
            )
        } else {
            (
                [0.30, 1.65, 2.45],
                6.5,
                2.5,
                0.42,
                assets.allied_unit_mat.clone(),
            )
        };

        let (interactive_slot, normal_mat) =
            if is_hero && let Some(slot) = assets.claim_interactive_slot(entity) {
                let handle = assets.interactive_slots[slot].clone();
                if let Some(mut mat) = materials.get_mut(&handle) {
                    mat.uniforms.time_and_params.w = hex_scale;
                    mat.uniforms.hit_dir_and_style.z = fresnel_power;
                    mat.uniforms.hit_dir_and_style.w = base_alpha;
                    mat.uniforms.shield_color = Vec4::new(color[0], color[1], color[2], 1.0);
                }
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
                    is_capital_or_player,
                    interactive_slot,
                    base_radius,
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
    player_q: Query<(Entity, &Position2D), With<Player>>,
    mut player_hits: MessageReader<PlayerHitMessage>,
    mut alien_hits: MessageReader<AlienHitMessage>,
) {
    let player_info = player_q.single().ok().map(|(e, p)| (e, p.0));
    for msg in player_hits.read() {
        if msg.shield_damage <= 0.0 {
            continue;
        }
        if let Some((player_entity, player_pos)) = player_info
            && let Some(slot) = assets.slot_for_owner(player_entity)
        {
            let dir = (msg.position - player_pos).normalize_or(Vec2::X);
            assets.flare_timer[slot] = 1.0;
            assets.hit_dir[slot] = dir;
        }
    }

    for msg in alien_hits.read() {
        if msg.shield_damage <= 0.0 {
            continue;
        }
        if let Some(slot) = assets.slot_for_owner(msg.alien_entity) {
            let dir = player_info
                .map(|(_, p_pos)| (p_pos - msg.position).normalize_or(Vec2::X))
                .unwrap_or(Vec2::X);
            assets.flare_timer[slot] = 1.0;
            assets.hit_dir[slot] = dir;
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
        Option<&'static Combatant>,
        Option<&'static Boss>,
        Option<&'static StrongholdCore>,
    ),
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

    // Release any interactive slot whose owner entity has been despawned.
    for slot in 0..INTERACTIVE_POOL_SIZE {
        if let Some(owner) = res.assets.slot_owners[slot]
            && parent_q.get(owner).is_err()
        {
            res.assets.slot_owners[slot] = None;
            res.assets.flare_timer[slot] = 0.0;
        }
    }

    // Advance shared palette timers once per frame (O(1)).
    if playing {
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
        let Ok((shield, combatant_opt, boss_opt, core_opt)) = parent_q.get(child_of.parent())
        else {
            continue;
        };

        let barrier_active = boss_opt.is_some_and(Boss::is_invulnerable)
            || core_opt.is_some_and(|c| c.barrier_active);

        if let Some(slot) = bubble.interactive_slot {
            let ratio = if barrier_active {
                1.0
            } else if shield.max > 0.0 {
                (shield.current / shield.max).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let handle = &res.assets.interactive_slots[slot];
            if let Some(mut mat) = res.materials.get_mut(handle) {
                mat.uniforms.time_and_params.y = ratio;
            }
        }

        // Sync bubble radius when player swaps hulls (changes `Combatant::hit_radius`).
        if let Some(combatant) = combatant_opt {
            let desired_radius = combatant.hit_radius + SHIELD_MARGIN_PX;
            if (bubble.base_radius - desired_radius).abs() > 0.5 {
                bubble.base_radius = desired_radius;
                tf.scale = Vec3::splat(desired_radius * 2.0);
            }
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
    fn should_show_hex_shield_covers_all_modes_and_states() {
        // Off hides everything, even active barriers.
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

        // CapitalsAndPlayer shows only hero/capital targets with active shield or barrier.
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

        // All shows any shielded unit or active barrier.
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
