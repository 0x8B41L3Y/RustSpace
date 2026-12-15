//! Procedural 2D combat VFX & "juice" systems:
//! - Floating world-space damage and loot pickup numbers (`FloatingTextVfx`)
//! - Directional hull-shatter debris shard bursts (`DebrisShardVfx`)
//! - Glowing directional shield-ripple impact arcs (`ShieldRippleVfx`)
//! - Expanding shockwave rings, laser/lightning beams, thruster/dash particles, and camera shake.

use std::f32::consts::{FRAC_PI_2, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::SystemParam;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::text::FontSize;
use domain::boss::{BossPhase, boss_profile};
use domain::config::{alien_hit_radius, laser_ammo_stats};
use domain::loot::LootKind;
use domain::models::{AlienType, LaserAmmoType};
use domain::progression::ship_hull_def;
use sim::{
    Alien, AlienDestroyedMessage, AlienHitMessage, Boss, BossDefeatedMessage,
    BossLockdownBrokenMessage, BossPhaseChangedMessage, BossPylonDestroyedMessage, BossShieldPylon,
    ChainLightningMessage, DefenseWaveClearedMessage, EmpBurstMessage,
    FactoryCycleCompletedMessage, FleetOrderIssuedMessage, FleetUnitDestroyedMessage, HomingRocket,
    LootCollectedMessage, MineDetonatedMessage, MortarExplodedMessage, OreDepositedMessage,
    OutpostStructurePlacedMessage, Player, PlayerDashMessage, PlayerDestroyedMessage,
    PlayerHitMessage, PlayerLoadout, Position2D, RailgunFiredMessage, RocketExplodedMessage,
    SectorChangedMessage, ShieldDrainMessage, StrongholdBarrierBrokenMessage,
    StrongholdCoreDestroyedMessage, StrongholdPylonDestroyedMessage, ThornsArcMessage,
};

use crate::AppSet;
use crate::camera::CameraShake;
use crate::settings::AppSettings;
use crate::visuals::VectorAssets;

const MAX_ACTIVE_PARTICLES: usize = 240;
const MAX_ACTIVE_DEBRIS_SHARDS: usize = 180;
const MAX_ACTIVE_FLOATING_TEXT: usize = 64;

const FIXED_TRAIL_INTERVAL_SECS: f32 = 1.0 / 60.0;

/// Cached procedural meshes for combat VFX (100% procedural geometry, zero external assets).
#[derive(Resource)]
struct VfxAssets {
    shard_diamond_mesh: Handle<Mesh>,
    shard_triangle_mesh: Handle<Mesh>,
}

/// Deterministic fast PRNG for VFX scatter, shard angles, and spin speeds.
#[derive(Resource)]
struct VfxRng(u32);

impl Default for VfxRng {
    fn default() -> Self {
        Self(0x5A17_BEEF)
    }
}

impl VfxRng {
    fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }

    /// Returns a deterministic float in `[0.0, 1.0)`.
    fn next_unit(&mut self) -> f32 {
        (self.next_u32() as f32) / (u32::MAX as f32)
    }

    /// Returns a deterministic float in `[min, max]`.
    fn range(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.next_unit()
    }
}

/// Brief white HDR flash on aliens when struck.
#[derive(Component)]
pub struct HitFlash(pub f32);

/// Expanding 2D Gizmos shockwave ring.
#[derive(Component)]
pub struct ExpandingRingVfx {
    pub origin: Vec2,
    pub max_radius: f32,
    pub elapsed: f32,
    pub duration: f32,
    pub color: Color,
}

/// Fading straight or jagged lightning beam drawn via 2D Gizmos.
#[derive(Component)]
pub struct BeamVfx {
    pub start: Vec2,
    pub end: Vec2,
    pub elapsed: f32,
    pub duration: f32,
    pub color: Color,
    pub jagged: bool,
}

/// Short-lived glowing sprite particle (thruster exhaust, dash afterimages, rocket embers).
#[derive(Component)]
pub struct ParticleVfx {
    pub velocity: Vec2,
    pub elapsed: f32,
    pub duration: f32,
    pub base_color: Color,
}

/// World-space floating damage / loot pickup text with ease-out upward drift and alpha fade.
#[derive(Component)]
pub struct FloatingTextVfx {
    pub start_pos: Vec2,
    pub drift_x: f32,
    pub rise_distance: f32,
    pub elapsed: f32,
    pub duration: f32,
    pub base_color: Color,
}

/// Directional glowing hull-shatter shard with radial velocity, drag, spin, and scale shrink.
#[derive(Component)]
pub struct DebrisShardVfx {
    pub velocity: Vec2,
    pub spin_speed: f32,
    pub initial_scale: f32,
    pub elapsed: f32,
    pub duration: f32,
}

/// Curved HDR shield-ripple arc drawn via `Gizmos::arc_2d` on shield impacts.
#[derive(Component)]
pub struct ShieldRippleVfx {
    pub target: Option<Entity>,
    pub origin: Vec2,
    pub center_angle: f32,
    pub arc_angle: f32,
    pub base_radius: f32,
    pub expand_px: f32,
    pub elapsed: f32,
    pub duration: f32,
    pub color: Color,
}

/// Plugin managing all transient combat VFX and pausing them cleanly whenever `SimPaused` is active.
pub struct CombatVfxPlugin;

impl Plugin for CombatVfxPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CameraShake>()
            .init_resource::<VfxRng>()
            .add_systems(Startup, init_vfx_assets)
            .add_systems(
                Update,
                (
                    spawn_combat_vfx_from_messages,
                    spawn_boss_vfx_system,
                    spawn_ore_deposit_vfx_system,
                    spawn_rocket_ember_trails.run_if(sim::systems::sim_is_playing),
                    tick_and_draw_vfx.run_if(sim::systems::sim_is_playing),
                    tick_floating_text_vfx.run_if(sim::systems::sim_is_playing),
                    tick_debris_shards_vfx.run_if(sim::systems::sim_is_playing),
                    tick_and_draw_shield_ripples_vfx.run_if(sim::systems::sim_is_playing),
                )
                    .chain()
                    .in_set(AppSet::Vfx),
            );
    }
}

/// Returns the canonical HDR neon color for each alien class (used for ships and hull-shatter shards).
#[must_use]
pub const fn alien_class_hdr_color(alien_type: AlienType) -> Color {
    match alien_type {
        AlienType::Swarmer => Color::srgb(2.6, 0.75, 0.25),
        AlienType::Skirmisher => Color::srgb(2.5, 2.0, 0.35),
        AlienType::Sniper => Color::srgb(2.8, 0.25, 0.45),
        AlienType::Juggernaut => Color::srgb(2.2, 0.35, 2.6),
        AlienType::AegisWeaver => Color::srgb(0.25, 2.6, 2.5),
        AlienType::HiveCarrier => Color::srgb(2.3, 0.35, 2.4),
        AlienType::Mite => Color::srgb(3.0, 0.55, 0.20),
        AlienType::Sapper => Color::srgb(2.8, 1.35, 0.25),
    }
}

fn init_vfx_assets(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    commands.insert_resource(VfxAssets {
        shard_diamond_mesh: meshes.add(build_diamond_shard_mesh()),
        shard_triangle_mesh: meshes.add(build_triangle_shard_mesh()),
    });
}

fn build_diamond_shard_mesh() -> Mesh {
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![
            [9.0, 0.0, 0.0],
            [0.0, 4.0, 0.0],
            [-7.0, 0.0, 0.0],
            [0.0, -4.0, 0.0],
        ],
    );
    mesh.insert_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
    mesh
}

fn build_triangle_shard_mesh() -> Mesh {
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![[8.5, 0.0, 0.0], [-5.5, 4.5, 0.0], [-4.0, -4.0, 0.0]],
    );
    mesh.insert_indices(Indices::U32(vec![0, 1, 2]));
    mesh
}

#[derive(SystemParam)]
struct VfxMessageReaders<'w, 's> {
    hit: MessageReader<'w, 's, AlienHitMessage>,
    alien_destroyed: MessageReader<'w, 's, AlienDestroyedMessage>,
    player_hit: MessageReader<'w, 's, PlayerHitMessage>,
    player_destroyed: MessageReader<'w, 's, PlayerDestroyedMessage>,
    loot: MessageReader<'w, 's, LootCollectedMessage>,
    dash: MessageReader<'w, 's, PlayerDashMessage>,
    rocket: MessageReader<'w, 's, RocketExplodedMessage>,
    emp: MessageReader<'w, 's, EmpBurstMessage>,
    railgun: MessageReader<'w, 's, RailgunFiredMessage>,
    mortar: MessageReader<'w, 's, MortarExplodedMessage>,
    chain: MessageReader<'w, 's, ChainLightningMessage>,
    drain: MessageReader<'w, 's, ShieldDrainMessage>,
    thorns: MessageReader<'w, 's, ThornsArcMessage>,
    sector: MessageReader<'w, 's, SectorChangedMessage>,
    mine: MessageReader<'w, 's, MineDetonatedMessage>,
    fleet_destroyed: MessageReader<'w, 's, FleetUnitDestroyedMessage>,
    fleet_order: MessageReader<'w, 's, FleetOrderIssuedMessage>,
    structure_placed: MessageReader<'w, 's, OutpostStructurePlacedMessage>,
    wave_cleared: MessageReader<'w, 's, DefenseWaveClearedMessage>,
}

type PylonPosQuery<'w, 's> =
    Query<'w, 's, &'static Position2D, (With<BossShieldPylon>, Without<Alien>, Without<Boss>)>;

#[allow(clippy::too_many_arguments)]
fn spawn_combat_vfx_from_messages(
    mut commands: Commands,
    settings: Res<AppSettings>,
    loadout: Res<PlayerLoadout>,
    vfx_assets: Res<VfxAssets>,
    vector_assets: Res<VectorAssets>,
    mut shake: ResMut<CameraShake>,
    mut rng: ResMut<VfxRng>,
    player_q: Query<(Entity, &Position2D), With<Player>>,
    alien_q: Query<(&Alien, &Position2D)>,
    boss_q: Query<(&Boss, &Position2D), Without<Alien>>,
    pylon_q: PylonPosQuery,
    particles_q: Query<(), With<ParticleVfx>>,
    debris_q: Query<(), With<DebrisShardVfx>>,
    texts_q: Query<(), With<FloatingTextVfx>>,
    mut msgs: VfxMessageReaders,
) {
    let player_info = player_q.single().ok().map(|(e, p)| (e, p.0));
    let mut particle_budget = MAX_ACTIVE_PARTICLES.saturating_sub(particles_q.iter().len());
    let mut debris_budget = MAX_ACTIVE_DEBRIS_SHARDS.saturating_sub(debris_q.iter().len());
    let mut text_budget = MAX_ACTIVE_FLOATING_TEXT.saturating_sub(texts_q.iter().len());

    // --- 1. Alien Hits: HitFlash + Floating Damage Numbers + Shield-Ripple Arc ---
    for msg in msgs.hit.read() {
        commands.entity(msg.alien_entity).try_insert(HitFlash(0.05));

        if msg.shield_damage > 0.0 {
            let radius = alien_q
                .get(msg.alien_entity)
                .map(|(a, _)| alien_hit_radius(a.alien_type))
                .or_else(|_| {
                    boss_q
                        .get(msg.alien_entity)
                        .map(|(b, _)| boss_profile(b.profile).hit_radius)
                })
                .or_else(|_| pylon_q.get(msg.alien_entity).map(|_| 24.0))
                .unwrap_or(28.0)
                + 8.0;
            let center_angle = if let Some((_, player_pos)) = player_info {
                let dir = player_pos - msg.position;
                dir.y.atan2(dir.x) + rng.range(-0.22, 0.22)
            } else {
                rng.range(0.0, TAU)
            };
            commands.spawn(ShieldRippleVfx {
                target: Some(msg.alien_entity),
                origin: msg.position,
                center_angle,
                arc_angle: 1.55,
                base_radius: radius,
                expand_px: 7.0,
                elapsed: 0.0,
                duration: 0.16,
                color: Color::srgb(0.35, 2.3, 3.4),
            });
        }

        if settings.show_damage_numbers && msg.damage >= 1.0 && text_budget > 0 {
            spawn_damage_number(&mut commands, &mut rng, msg);
            text_budget -= 1;
        }
    }

    // --- 2. Alien Destroyed: Hull-Shatter Debris Burst + Shockwave Rings + Boss Shake ---
    for msg in msgs.alien_destroyed.read() {
        let is_heavy = matches!(
            msg.alien_type,
            AlienType::Juggernaut | AlienType::HiveCarrier
        );
        let class_color = alien_class_hdr_color(msg.alien_type);

        // Bright core flash ring
        commands.spawn(ExpandingRingVfx {
            origin: msg.position,
            max_radius: if is_heavy { 135.0 } else { 64.0 },
            elapsed: 0.0,
            duration: if is_heavy { 0.42 } else { 0.26 },
            color: class_color,
        });

        if is_heavy {
            commands.spawn(ExpandingRingVfx {
                origin: msg.position,
                max_radius: 92.0,
                elapsed: 0.0,
                duration: 0.30,
                color: Color::srgb(3.4, 2.6, 1.4),
            });
            if settings.screen_shake {
                shake.intensity = shake.intensity.max(10.5);
            }
        }

        let shard_count = if is_heavy {
            22
        } else if msg.alien_type == AlienType::Mite {
            10
        } else {
            14
        };
        let spawn_count = shard_count.min(debris_budget);
        if spawn_count > 0 {
            spawn_debris_burst(
                &mut commands,
                &vfx_assets,
                vector_assets.alien_base_mat(msg.alien_type),
                &mut rng,
                msg.position,
                spawn_count,
                if is_heavy { 1.35 } else { 1.0 },
            );
            debris_budget -= spawn_count;
        }
    }

    // --- 2b. Fleet Unit Destroyed: Cyan Hull-Shatter Debris Burst + Shockwave Ring ---
    for msg in msgs.fleet_destroyed.read() {
        commands.spawn(ExpandingRingVfx {
            origin: msg.position,
            max_radius: 60.0,
            elapsed: 0.0,
            duration: 0.26,
            color: Color::srgb(0.35, 2.5, 3.2),
        });
        let spawn_count = 14usize.min(debris_budget);
        if spawn_count > 0 {
            spawn_debris_burst(
                &mut commands,
                &vfx_assets,
                vector_assets.debris_player_mat.clone(),
                &mut rng,
                msg.position,
                spawn_count,
                1.0,
            );
            debris_budget -= spawn_count;
        }
    }

    // --- 2c. RTS Fleet Order Issued: Pulsing Tactical Waypoint Ring ---
    for msg in msgs.fleet_order.read() {
        let color = if msg.is_attack {
            Color::srgb(3.0, 0.55, 0.25)
        } else {
            Color::srgb(0.25, 2.8, 1.45)
        };
        commands.spawn(ExpandingRingVfx {
            origin: msg.target_pos,
            max_radius: 42.0,
            elapsed: 0.0,
            duration: 0.32,
            color,
        });
    }

    // --- 2d. Explicit Structure/Turret Placement & Wave Cleared Bloom Rings ---
    for msg in msgs.structure_placed.read() {
        commands.spawn(ExpandingRingVfx {
            origin: msg.position,
            max_radius: 68.0,
            elapsed: 0.0,
            duration: 0.34,
            color: Color::srgb(0.35, 2.9, 2.2),
        });
    }
    for _ in msgs.wave_cleared.read() {
        if let Some((_, p_pos)) = player_info {
            commands.spawn(ExpandingRingVfx {
                origin: p_pos,
                max_radius: 160.0,
                elapsed: 0.0,
                duration: 0.55,
                color: Color::srgb(3.2, 2.4, 0.45),
            });
        }
    }

    // --- 3. Player Hit: Shield-Ripple Arc + Hull-Warning Pulse & Subtle Shake ---
    for msg in msgs.player_hit.read() {
        let (target_entity, origin) =
            player_info.map_or((None, msg.position), |(e, p)| (Some(e), p));
        let hull_radius = ship_hull_def(loadout.active_hull).hit_radius;

        if msg.shield_damage > 0.0 {
            let angle = rng.range(0.0, TAU);
            commands.spawn(ShieldRippleVfx {
                target: target_entity,
                origin,
                center_angle: angle,
                arc_angle: 1.85,
                base_radius: hull_radius + 10.0,
                expand_px: 10.0,
                elapsed: 0.0,
                duration: 0.20,
                color: Color::srgb(0.35, 2.8, 3.8),
            });
        }

        if msg.hp_damage > 0.0 {
            commands.spawn(ExpandingRingVfx {
                origin,
                max_radius: hull_radius + 28.0,
                elapsed: 0.0,
                duration: 0.22,
                color: Color::srgb(3.4, 0.28, 0.32),
            });
            if settings.screen_shake {
                shake.intensity = shake.intensity.max(4.5);
            }
        }
    }

    // --- 4. Player Destroyed: Heavy Debris Burst + Double Shockwave + Shake ---
    for msg in msgs.player_destroyed.read() {
        let hull_color = Color::srgb(0.45, 2.4, 3.2);
        commands.spawn(ExpandingRingVfx {
            origin: msg.position,
            max_radius: 150.0,
            elapsed: 0.0,
            duration: 0.48,
            color: hull_color,
        });
        commands.spawn(ExpandingRingVfx {
            origin: msg.position,
            max_radius: 96.0,
            elapsed: 0.0,
            duration: 0.34,
            color: Color::srgb(3.6, 1.2, 0.35),
        });
        let spawn_count = 22usize.min(debris_budget);
        if spawn_count > 0 {
            spawn_debris_burst(
                &mut commands,
                &vfx_assets,
                vector_assets.debris_player_mat.clone(),
                &mut rng,
                msg.position,
                spawn_count,
                1.3,
            );
            debris_budget -= spawn_count;
        }
        if settings.screen_shake {
            shake.intensity = shake.intensity.max(11.0);
        }
    }

    // --- 5. Loot Collected: Floating Pickup Pop-up above Player ---
    for msg in msgs.loot.read() {
        if text_budget == 0 {
            break;
        }
        let anchor = player_info.map_or(msg.pos, |(_, p)| p);
        spawn_loot_popup(&mut commands, &mut rng, anchor, msg);
        text_budget -= 1;
    }

    // --- 6. Dash, Rockets, EMP, Railgun, Mortar, Arc, SAB, Thorns, Sector, Mines ---
    for msg in msgs.dash.read() {
        for i in 0..5 {
            if particle_budget == 0 {
                break;
            }
            let t = i as f32 / 4.0;
            let p = msg.start.lerp(msg.end, t);
            commands.spawn((
                Sprite::from_color(Color::srgba(0.3, 2.4, 3.2, 0.75), Vec2::splat(12.0)),
                Transform::from_xyz(p.x, p.y, 6.0),
                ParticleVfx {
                    velocity: Vec2::ZERO,
                    elapsed: 0.0,
                    duration: 0.25,
                    base_color: Color::srgb(0.3, 2.4, 3.2),
                },
            ));
            particle_budget -= 1;
        }
    }

    for msg in msgs.rocket.read() {
        commands.spawn(ExpandingRingVfx {
            origin: msg.pos,
            max_radius: 55.0,
            elapsed: 0.0,
            duration: 0.28,
            color: Color::srgb(3.2, 1.3, 0.2),
        });
    }

    for msg in msgs.emp.read() {
        commands.spawn(ExpandingRingVfx {
            origin: msg.pos,
            max_radius: msg.radius,
            elapsed: 0.0,
            duration: 0.45,
            color: Color::srgb(0.3, 2.6, 3.4),
        });
    }

    for msg in msgs.railgun.read() {
        commands.spawn(BeamVfx {
            start: msg.start,
            end: msg.end,
            elapsed: 0.0,
            duration: 0.22,
            color: Color::srgb(1.4, 3.0, 3.6),
            jagged: false,
        });
        if settings.screen_shake {
            shake.intensity = shake.intensity.max(7.0);
        }
    }

    for msg in msgs.mortar.read() {
        commands.spawn(ExpandingRingVfx {
            origin: msg.pos,
            max_radius: msg.radius,
            elapsed: 0.0,
            duration: 0.35,
            color: Color::srgb(3.2, 1.1, 0.2),
        });
    }

    for msg in msgs.chain.read() {
        commands.spawn(BeamVfx {
            start: msg.from,
            end: msg.to,
            elapsed: 0.0,
            duration: 0.2,
            color: Color::srgb(3.2, 2.6, 0.4),
            jagged: true,
        });
    }

    for msg in msgs.drain.read() {
        commands.spawn(BeamVfx {
            start: msg.from,
            end: msg.to,
            elapsed: 0.0,
            duration: 0.22,
            color: Color::srgb(2.2, 0.4, 3.2),
            jagged: false,
        });
    }

    for msg in msgs.thorns.read() {
        commands.spawn(BeamVfx {
            start: msg.from,
            end: msg.to,
            elapsed: 0.0,
            duration: 0.22,
            color: Color::srgb(0.3, 2.8, 3.4),
            jagged: true,
        });
    }

    for msg in msgs.sector.read() {
        commands.spawn(ExpandingRingVfx {
            origin: msg.arrival_pos,
            max_radius: 280.0,
            elapsed: 0.0,
            duration: 0.55,
            color: Color::srgb(0.45, 2.8, 3.6),
        });
        commands.spawn(ExpandingRingVfx {
            origin: msg.arrival_pos,
            max_radius: 190.0,
            elapsed: 0.0,
            duration: 0.42,
            color: Color::srgb(2.2, 0.5, 3.4),
        });
    }

    for msg in msgs.mine.read() {
        commands.spawn(ExpandingRingVfx {
            origin: msg.pos,
            max_radius: msg.radius,
            elapsed: 0.0,
            duration: 0.38,
            color: Color::srgb(3.4, 0.25, 0.30),
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_boss_vfx_system(
    mut commands: Commands,
    settings: Res<AppSettings>,
    vfx_assets: Res<VfxAssets>,
    vector_assets: Res<VectorAssets>,
    mut shake: ResMut<CameraShake>,
    mut rng: ResMut<VfxRng>,
    mut phase_msgs: MessageReader<BossPhaseChangedMessage>,
    mut pylon_msgs: MessageReader<BossPylonDestroyedMessage>,
    mut lockdown_msgs: MessageReader<BossLockdownBrokenMessage>,
    mut defeated_msgs: MessageReader<BossDefeatedMessage>,
    mut sh_pylon_msgs: MessageReader<StrongholdPylonDestroyedMessage>,
    mut sh_barrier_msgs: MessageReader<StrongholdBarrierBrokenMessage>,
    mut sh_core_msgs: MessageReader<StrongholdCoreDestroyedMessage>,
) {
    for msg in phase_msgs.read() {
        let color = match msg.phase {
            BossPhase::Phase1Pressure => Color::srgb(3.0, 1.8, 0.35),
            BossPhase::Phase2ShieldLockdown => Color::srgb(0.45, 2.8, 3.6),
            BossPhase::Phase3Overdrive => Color::srgb(3.6, 0.35, 0.95),
        };
        commands.spawn(ExpandingRingVfx {
            origin: msg.pos,
            max_radius: 220.0,
            elapsed: 0.0,
            duration: 0.55,
            color,
        });
        let label = match msg.phase {
            BossPhase::Phase1Pressure => "BOSS ENGAGED",
            BossPhase::Phase2ShieldLockdown => "SHIELD LOCKDOWN!",
            BossPhase::Phase3Overdrive => "OVERDRIVE!",
        };
        let start_pos = msg.pos + Vec2::new(0.0, 74.0);
        let text_color = Color::srgb(1.0, 0.86, 0.38);
        commands.spawn((
            FloatingTextVfx {
                start_pos,
                drift_x: 0.0,
                rise_distance: 54.0,
                elapsed: 0.0,
                duration: 1.25,
                base_color: text_color,
            },
            Text2d::new(label),
            TextFont {
                font_size: FontSize::Px(17.0),
                ..default()
            },
            TextColor(text_color),
            Transform::from_xyz(start_pos.x, start_pos.y, 19.5),
        ));
    }

    for msg in pylon_msgs.read() {
        commands.spawn(ExpandingRingVfx {
            origin: msg.pos,
            max_radius: 95.0,
            elapsed: 0.0,
            duration: 0.34,
            color: Color::srgb(0.45, 2.9, 3.6),
        });
        spawn_debris_burst(
            &mut commands,
            &vfx_assets,
            vector_assets.debris_player_mat.clone(),
            &mut rng,
            msg.pos,
            14,
            1.15,
        );
    }

    for msg in lockdown_msgs.read() {
        commands.spawn(ExpandingRingVfx {
            origin: msg.pos,
            max_radius: 260.0,
            elapsed: 0.0,
            duration: 0.58,
            color: Color::srgb(3.4, 2.5, 0.55),
        });
        if settings.screen_shake {
            shake.intensity = shake.intensity.max(9.0);
        }
        let start_pos = msg.pos + Vec2::new(0.0, 82.0);
        let text_color = Color::srgb(0.45, 0.96, 1.0);
        commands.spawn((
            FloatingTextVfx {
                start_pos,
                drift_x: 0.0,
                rise_distance: 58.0,
                elapsed: 0.0,
                duration: 1.35,
                base_color: text_color,
            },
            Text2d::new("BARRIER SHATTERED!"),
            TextFont {
                font_size: FontSize::Px(18.0),
                ..default()
            },
            TextColor(text_color),
            Transform::from_xyz(start_pos.x, start_pos.y, 19.5),
        ));
    }

    for msg in defeated_msgs.read() {
        let prof = boss_profile(msg.profile);
        let primary = Color::srgb(
            prof.primary_color_rgb[0],
            prof.primary_color_rgb[1],
            prof.primary_color_rgb[2],
        );
        for (radius, dur, color) in [
            (280.0, 0.72, primary),
            (190.0, 0.50, Color::srgb(3.6, 2.4, 0.65)),
            (120.0, 0.36, Color::srgb(3.8, 3.6, 3.2)),
        ] {
            commands.spawn(ExpandingRingVfx {
                origin: msg.pos,
                max_radius: radius,
                elapsed: 0.0,
                duration: dur,
                color,
            });
        }
        spawn_debris_burst(
            &mut commands,
            &vfx_assets,
            vector_assets.juggernaut_mat.clone(),
            &mut rng,
            msg.pos,
            34,
            1.75,
        );
        if settings.screen_shake {
            shake.intensity = shake.intensity.max(16.0);
        }
    }

    for msg in sh_pylon_msgs.read() {
        commands.spawn(ExpandingRingVfx {
            origin: msg.pos,
            max_radius: 105.0,
            elapsed: 0.0,
            duration: 0.36,
            color: Color::srgb(0.45, 2.9, 3.6),
        });
        spawn_debris_burst(
            &mut commands,
            &vfx_assets,
            vector_assets.debris_player_mat.clone(),
            &mut rng,
            msg.pos,
            14,
            1.15,
        );
    }

    for msg in sh_barrier_msgs.read() {
        commands.spawn(ExpandingRingVfx {
            origin: msg.core_pos,
            max_radius: 260.0,
            elapsed: 0.0,
            duration: 0.56,
            color: Color::srgb(3.4, 2.5, 0.55),
        });
        if settings.screen_shake {
            shake.intensity = shake.intensity.max(9.0);
        }
    }

    for msg in sh_core_msgs.read() {
        let prof = boss_profile(msg.boss_profile);
        let primary = Color::srgb(
            prof.primary_color_rgb[0],
            prof.primary_color_rgb[1],
            prof.primary_color_rgb[2],
        );
        for (radius, dur, color) in [
            (310.0, 0.78, primary),
            (205.0, 0.52, Color::srgb(3.6, 2.4, 0.65)),
        ] {
            commands.spawn(ExpandingRingVfx {
                origin: msg.core_pos,
                max_radius: radius,
                elapsed: 0.0,
                duration: dur,
                color,
            });
        }
        spawn_debris_burst(
            &mut commands,
            &vfx_assets,
            vector_assets.juggernaut_mat.clone(),
            &mut rng,
            msg.core_pos,
            30,
            1.7,
        );
        if settings.screen_shake {
            shake.intensity = shake.intensity.max(15.0);
        }
    }
}

fn spawn_ore_deposit_vfx_system(
    mut commands: Commands,
    settings: Res<AppSettings>,
    texts_q: Query<(), With<FloatingTextVfx>>,
    mut ore_msgs: MessageReader<OreDepositedMessage>,
    mut factory_msgs: MessageReader<FactoryCycleCompletedMessage>,
) {
    if !settings.show_damage_numbers {
        ore_msgs.clear();
        factory_msgs.clear();
        return;
    }
    let mut text_budget = MAX_ACTIVE_FLOATING_TEXT.saturating_sub(texts_q.iter().len());
    for msg in ore_msgs.read() {
        if msg.from_offscreen || msg.amount == 0 || text_budget == 0 {
            continue;
        }
        text_budget -= 1;
        let start_pos = msg.hub_pos + Vec2::new(0.0, 52.0);
        let color = Color::srgb(0.98, 0.84, 0.34);
        commands.spawn((
            FloatingTextVfx {
                start_pos,
                drift_x: 0.0,
                rise_distance: 46.0,
                elapsed: 0.0,
                duration: 0.95,
                base_color: color,
            },
            Text2d::new(format!("+{} ORE", msg.amount)),
            TextFont {
                font_size: FontSize::Px(13.5),
                ..default()
            },
            TextColor(color),
            Transform::from_xyz(start_pos.x, start_pos.y, 19.0),
        ));
    }
    for msg in factory_msgs.read() {
        if msg.from_offscreen || msg.summary.is_empty() || text_budget == 0 {
            continue;
        }
        text_budget -= 1;
        let start_pos = msg.pos + Vec2::new(0.0, 44.0);
        let color = match msg.kind {
            domain::industry::FactoryKind::ScrapSmelter => Color::srgb(1.0, 0.72, 0.34),
            domain::industry::FactoryKind::MunitionsForge => Color::srgb(0.55, 0.92, 1.0),
            domain::industry::FactoryKind::FleetShipyard => Color::srgb(0.45, 1.0, 0.72),
        };
        commands.spawn((
            FloatingTextVfx {
                start_pos,
                drift_x: 0.0,
                rise_distance: 48.0,
                elapsed: 0.0,
                duration: 1.05,
                base_color: color,
            },
            Text2d::new(msg.summary.clone()),
            TextFont {
                font_size: FontSize::Px(13.5),
                ..default()
            },
            TextColor(color),
            Transform::from_xyz(start_pos.x, start_pos.y, 19.0),
        ));
    }
}

fn spawn_damage_number(commands: &mut Commands, rng: &mut VfxRng, msg: &AlienHitMessage) {
    let dmg_int = msg.damage.round().max(1.0) as u32;
    let high_impact = msg.damage >= 2_200.0;

    // Non-HDR sRGB colors (<= 0.98) keep digits razor-sharp under HDR Bloom.
    let (label, color, font_px) = if msg.ammo_type == LaserAmmoType::Sab {
        let text = if msg.shield_damage >= 1.0 {
            format!(
                "+{} SHD",
                format_with_commas(msg.shield_damage.round() as u32)
            )
        } else {
            format_with_commas(dmg_int)
        };
        (
            text,
            Color::srgb(0.84, 0.50, 0.98),
            if high_impact { 16.5 } else { 13.5 },
        )
    } else if msg.ammo_type == LaserAmmoType::Acid && msg.damage < 600.0 {
        (
            format_with_commas(dmg_int),
            Color::srgb(0.45, 0.96, 0.42),
            12.5,
        )
    } else if high_impact {
        (
            format!("{}!", format_with_commas(dmg_int)),
            Color::srgb(0.98, 0.90, 0.44),
            18.0,
        )
    } else if msg.shield_damage > msg.hp_damage {
        (
            format_with_commas(dmg_int),
            Color::srgb(0.56, 0.92, 0.98),
            13.5,
        )
    } else {
        (
            format_with_commas(dmg_int),
            Color::srgb(0.98, 0.84, 0.54),
            13.5,
        )
    };

    let scatter_x = rng.range(-18.0, 18.0);
    let start_pos = msg.position + Vec2::new(scatter_x, 22.0 + rng.range(0.0, 8.0));

    commands.spawn((
        FloatingTextVfx {
            start_pos,
            drift_x: rng.range(-8.0, 8.0),
            rise_distance: if high_impact { 54.0 } else { 42.0 },
            elapsed: 0.0,
            duration: 0.68,
            base_color: color,
        },
        Text2d::new(label),
        TextFont {
            font_size: FontSize::Px(font_px),
            ..default()
        },
        TextColor(color),
        Transform::from_xyz(start_pos.x, start_pos.y, 18.0),
    ));
}

fn spawn_loot_popup(
    commands: &mut Commands,
    rng: &mut VfxRng,
    player_pos: Vec2,
    msg: &LootCollectedMessage,
) {
    let mut parts = Vec::new();
    if msg.reward.credits > 0 {
        parts.push(format!("+{} C", format_with_commas(msg.reward.credits)));
    }
    if msg.reward.scrap > 0 {
        parts.push(format!("+{} SCRAP", format_with_commas(msg.reward.scrap)));
    }
    if let Some((ammo_type, qty)) = msg.reward.ammo
        && qty > 0
    {
        parts.push(format!("+{qty} {}", laser_ammo_stats(ammo_type).code));
    }
    if msg.reward.rockets > 0 {
        parts.push(format!("+{} RKT", msg.reward.rockets));
    }
    if parts.is_empty() {
        return;
    }

    let color = match msg.kind {
        LootKind::BonusBox => Color::srgb(0.98, 0.88, 0.42),
        LootKind::CargoDrop => Color::srgb(0.42, 0.96, 0.68),
    };
    let start_pos = player_pos + Vec2::new(rng.range(-10.0, 10.0), 42.0);

    commands.spawn((
        FloatingTextVfx {
            start_pos,
            drift_x: 0.0,
            rise_distance: 52.0,
            elapsed: 0.0,
            duration: 0.95,
            base_color: color,
        },
        Text2d::new(parts.join("  ")),
        TextFont {
            font_size: FontSize::Px(14.0),
            ..default()
        },
        TextColor(color),
        Transform::from_xyz(start_pos.x, start_pos.y, 19.0),
    ));
}

#[allow(clippy::too_many_arguments)]
fn spawn_debris_burst(
    commands: &mut Commands,
    assets: &VfxAssets,
    shared_mat: Handle<ColorMaterial>,
    rng: &mut VfxRng,
    origin: Vec2,
    count: usize,
    scale_mult: f32,
) {
    for i in 0..count {
        let base_angle = (i as f32 / count as f32) * TAU;
        let angle = base_angle + rng.range(-0.24, 0.24);
        let speed = rng.range(120.0, 360.0) * scale_mult.min(1.25);
        let vel = Vec2::new(angle.cos(), angle.sin()) * speed;
        let duration = rng.range(0.45, 0.75);
        let initial_scale = rng.range(0.55, 1.15) * scale_mult;
        let spin_speed = rng.range(-10.0, 10.0);

        let mesh = if i % 2 == 0 {
            assets.shard_diamond_mesh.clone()
        } else {
            assets.shard_triangle_mesh.clone()
        };

        commands.spawn((
            DebrisShardVfx {
                velocity: vel,
                spin_speed,
                initial_scale,
                elapsed: 0.0,
                duration,
            },
            Mesh2d(mesh),
            MeshMaterial2d(shared_mat.clone()),
            Transform::from_xyz(origin.x, origin.y, 11.0)
                .with_rotation(Quat::from_rotation_z(angle))
                .with_scale(Vec3::splat(initial_scale)),
        ));
    }
}

fn spawn_rocket_ember_trails(
    mut commands: Commands,
    time: Res<Time>,
    mut trail_timer: Local<f32>,
    rockets: Query<(&Position2D, &HomingRocket)>,
    particles_q: Query<(), With<ParticleVfx>>,
) {
    if rockets.is_empty() {
        *trail_timer = 0.0;
        return;
    }
    *trail_timer += time.delta_secs();
    if *trail_timer < FIXED_TRAIL_INTERVAL_SECS {
        return;
    }
    *trail_timer = (*trail_timer - FIXED_TRAIL_INTERVAL_SECS).min(FIXED_TRAIL_INTERVAL_SECS);

    let mut particle_budget = MAX_ACTIVE_PARTICLES.saturating_sub(particles_q.iter().len());
    for (pos, rocket) in &rockets {
        if particle_budget == 0 {
            break;
        }
        particle_budget -= 1;
        let back = Vec2::new(-rocket.angle.cos(), -rocket.angle.sin());
        commands.spawn((
            Sprite::from_color(Color::srgb(3.0, 1.1, 0.2), Vec2::splat(3.5)),
            Transform::from_xyz(pos.0.x, pos.0.y, 7.5),
            ParticleVfx {
                velocity: back * 45.0,
                elapsed: 0.0,
                duration: 0.22,
                base_color: Color::srgb(3.0, 1.1, 0.2),
            },
        ));
    }
}

fn tick_and_draw_vfx(
    mut commands: Commands,
    time: Res<Time>,
    mut gizmos: Gizmos,
    mut rings: Query<(Entity, &mut ExpandingRingVfx)>,
    mut beams: Query<(Entity, &mut BeamVfx)>,
    mut particles: Query<(Entity, &mut ParticleVfx, &mut Transform, &mut Sprite)>,
) {
    let dt = time.delta_secs();

    for (entity, mut ring) in &mut rings {
        ring.elapsed += dt;
        let t = (ring.elapsed / ring.duration).clamp(0.0, 1.0);
        let radius = ring.max_radius * t;
        let alpha = 1.0 - t;
        let color = ring.color.with_alpha(alpha);
        gizmos.circle_2d(Isometry2d::from_translation(ring.origin), radius, color);
        if ring.elapsed >= ring.duration {
            commands.entity(entity).despawn();
        }
    }

    for (entity, mut beam) in &mut beams {
        beam.elapsed += dt;
        let t = (beam.elapsed / beam.duration).clamp(0.0, 1.0);
        let color = beam.color.with_alpha(1.0 - t);
        if beam.jagged {
            // 3-segment jagged lightning bolt
            let dir = beam.end - beam.start;
            let perp = Vec2::new(-dir.y, dir.x).normalize_or_zero();
            let p1 = beam.start.lerp(beam.end, 0.33) + perp * 12.0;
            let p2 = beam.start.lerp(beam.end, 0.66) - perp * 12.0;
            gizmos.line_2d(beam.start, p1, color);
            gizmos.line_2d(p1, p2, color);
            gizmos.line_2d(p2, beam.end, color);
        } else {
            gizmos.line_2d(beam.start, beam.end, color);
        }
        if beam.elapsed >= beam.duration {
            commands.entity(entity).despawn();
        }
    }

    for (entity, mut particle, mut transform, mut sprite) in &mut particles {
        particle.elapsed += dt;
        let t = (particle.elapsed / particle.duration).clamp(0.0, 1.0);
        transform.translation.x += particle.velocity.x * dt;
        transform.translation.y += particle.velocity.y * dt;
        sprite.color = particle.base_color.with_alpha(1.0 - t);
        if particle.elapsed >= particle.duration {
            commands.entity(entity).despawn();
        }
    }
}

fn tick_floating_text_vfx(
    mut commands: Commands,
    time: Res<Time>,
    mut q: Query<(Entity, &mut FloatingTextVfx, &mut Transform, &mut TextColor)>,
) {
    let dt = time.delta_secs();
    for (entity, mut vfx, mut transform, mut text_color) in &mut q {
        vfx.elapsed += dt;
        let t = (vfx.elapsed / vfx.duration).clamp(0.0, 1.0);
        // Cubic ease-out vertical rise
        let ease_out = 1.0 - (1.0 - t).powi(3);
        transform.translation.x = vfx.start_pos.x + vfx.drift_x * ease_out;
        transform.translation.y = vfx.start_pos.y + vfx.rise_distance * ease_out;

        // Hold full opacity briefly, then smoothly fade to 0.0
        let alpha = if t < 0.25 {
            1.0
        } else {
            1.0 - ((t - 0.25) / 0.75).clamp(0.0, 1.0)
        };
        text_color.0 = vfx.base_color.with_alpha(alpha);

        if vfx.elapsed >= vfx.duration {
            commands.entity(entity).despawn();
        }
    }
}

fn tick_debris_shards_vfx(
    mut commands: Commands,
    time: Res<Time>,
    mut q: Query<(Entity, &mut DebrisShardVfx, &mut Transform)>,
) {
    let dt = time.delta_secs();
    let drag = (-3.5 * dt).exp();

    for (entity, mut shard, mut transform) in &mut q {
        shard.elapsed += dt;
        let t = (shard.elapsed / shard.duration).clamp(0.0, 1.0);

        shard.velocity *= drag;
        transform.translation.x += shard.velocity.x * dt;
        transform.translation.y += shard.velocity.y * dt;
        transform.rotate_z(shard.spin_speed * dt);

        let scale = (shard.initial_scale * (1.0 - 0.95 * t)).max(0.02);
        transform.scale = Vec3::splat(scale);

        if shard.elapsed >= shard.duration {
            commands.entity(entity).despawn();
        }
    }
}

fn tick_and_draw_shield_ripples_vfx(
    mut commands: Commands,
    time: Res<Time>,
    mut gizmos: Gizmos,
    pos_q: Query<&Position2D>,
    mut ripples: Query<(Entity, &mut ShieldRippleVfx)>,
) {
    let dt = time.delta_secs();

    for (entity, mut ripple) in &mut ripples {
        ripple.elapsed += dt;
        let t = (ripple.elapsed / ripple.duration).clamp(0.0, 1.0);

        if let Some(target) = ripple.target
            && let Ok(pos) = pos_q.get(target)
        {
            ripple.origin = pos.0;
        }

        let radius = ripple.base_radius + ripple.expand_px * t;
        let alpha = 1.0 - t;
        // `Gizmos::arc_2d` centers its arc around +Y at identity rotation, so offset by -FRAC_PI_2.
        let iso = Isometry2d::new(
            ripple.origin,
            Rot2::radians(ripple.center_angle - FRAC_PI_2),
        );
        gizmos
            .arc_2d(
                iso,
                ripple.arc_angle,
                radius,
                ripple.color.with_alpha(alpha),
            )
            .resolution(20);
        // Subtle inner secondary ripple echo
        gizmos
            .arc_2d(
                iso,
                ripple.arc_angle * 0.72,
                (radius - 3.5).max(4.0),
                ripple.color.with_alpha(alpha * 0.55),
            )
            .resolution(16);

        if ripple.elapsed >= ripple.duration {
            commands.entity(entity).despawn();
        }
    }
}

fn format_with_commas(value: u32) -> String {
    let s = value.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}
