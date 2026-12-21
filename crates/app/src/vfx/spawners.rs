//! Message-driven combat VFX spawners (explosions, debris, shields, beams, dash trails).

use std::f32::consts::TAU;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::boss::boss_profile;
use domain::config::alien_hit_radius;
use domain::models::AlienType;
use domain::progression::ship_hull_def;
use domain::settings::LightPoolMode;
use sim::{
    Alien, AlienDestroyedMessage, AlienHitMessage, Boss, BossShieldPylon, ChainLightningMessage,
    DefenseWaveClearedMessage, EmpBurstMessage, FleetOrderIssuedMessage, FleetUnitDestroyedMessage,
    LootCollectedMessage, MineDetonatedMessage, MortarExplodedMessage,
    OutpostStructurePlacedMessage, Player, PlayerDashMessage, PlayerDestroyedMessage,
    PlayerHitMessage, PlayerLoadout, Position2D, RailgunFiredMessage, RocketExplodedMessage,
    SectorChangedMessage, SectorScoped, ShieldDrainMessage, ThornsArcMessage,
};

use crate::camera::CameraShake;
use crate::settings::AppSettings;
use crate::visuals::VectorAssets;

use super::floating_text::{spawn_damage_number, spawn_loot_popup};
use super::{
    BeamVfx, DebrisShardVfx, ExpandingRingVfx, FloatingTextVfx, HitFlash, LightPoolVfx,
    MAX_ACTIVE_DEBRIS_SHARDS, MAX_ACTIVE_FLOATING_TEXT, MAX_ACTIVE_LIGHT_POOLS,
    MAX_ACTIVE_PARTICLES, ParticleVfx, ShieldRippleVfx, VfxAssets, VfxRng, alien_class_hdr_color,
    spawn_impact_light_pool,
};

#[derive(SystemParam)]
pub(super) struct VfxMessageReaders<'w, 's> {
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

pub(super) type PylonPosQuery<'w, 's> =
    Query<'w, 's, &'static Position2D, (With<BossShieldPylon>, Without<Alien>, Without<Boss>)>;

#[derive(SystemParam)]
pub(super) struct CombatVfxResources<'w> {
    settings: Res<'w, AppSettings>,
    loadout: Res<'w, PlayerLoadout>,
    vfx_assets: Res<'w, VfxAssets>,
    vector_assets: Res<'w, VectorAssets>,
    shake: ResMut<'w, CameraShake>,
    rng: ResMut<'w, VfxRng>,
}

#[derive(SystemParam)]
pub(super) struct CombatVfxQueries<'w, 's> {
    player_q: Query<'w, 's, (Entity, &'static Position2D), With<Player>>,
    alien_q: Query<'w, 's, (&'static Alien, &'static Position2D)>,
    boss_q: Query<'w, 's, (&'static Boss, &'static Position2D), Without<Alien>>,
    pylon_q: PylonPosQuery<'w, 's>,
    particles_q: Query<'w, 's, (), With<ParticleVfx>>,
    debris_q: Query<'w, 's, (), With<DebrisShardVfx>>,
    texts_q: Query<'w, 's, (), With<FloatingTextVfx>>,
    pools_q: Query<'w, 's, (), With<LightPoolVfx>>,
}

pub(super) fn spawn_combat_vfx_from_messages(
    mut commands: Commands,
    res: CombatVfxResources,
    q: CombatVfxQueries,
    mut msgs: VfxMessageReaders,
) {
    let CombatVfxResources {
        settings,
        loadout,
        vfx_assets,
        vector_assets,
        mut shake,
        mut rng,
    } = res;
    let CombatVfxQueries {
        player_q,
        alien_q,
        boss_q,
        pylon_q,
        particles_q,
        debris_q,
        texts_q,
        pools_q,
    } = q;
    let player_info = player_q.single().ok().map(|(e, p)| (e, p.0));
    let vfx_density = settings.graphics.vfx_density;
    let particle_cap = vfx_density.scaled_cap(MAX_ACTIVE_PARTICLES);
    let debris_cap = vfx_density.scaled_cap(MAX_ACTIVE_DEBRIS_SHARDS);
    let mut particle_budget = particle_cap.saturating_sub(particles_q.iter().len());
    let mut debris_budget = debris_cap.saturating_sub(debris_q.iter().len());
    let mut text_budget = MAX_ACTIVE_FLOATING_TEXT.saturating_sub(texts_q.iter().len());
    let mut pool_budget = if settings.graphics.light_pools != LightPoolMode::Off {
        vfx_density
            .scaled_cap(MAX_ACTIVE_LIGHT_POOLS)
            .saturating_sub(pools_q.iter().len())
    } else {
        0
    };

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
            commands.spawn((
                SectorScoped,
                ShieldRippleVfx {
                    target: Some(msg.alien_entity),
                    origin: msg.position,
                    center_angle,
                    arc_angle: 1.55,
                    base_radius: radius,
                    expand_px: 7.0,
                    elapsed: 0.0,
                    duration: 0.16,
                    color: Color::srgb(0.35, 2.3, 3.4),
                },
            ));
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
        commands.spawn((
            SectorScoped,
            ExpandingRingVfx {
                origin: msg.position,
                max_radius: if is_heavy { 135.0 } else { 64.0 },
                elapsed: 0.0,
                duration: if is_heavy { 0.42 } else { 0.26 },
                color: class_color,
            },
        ));

        if is_heavy {
            commands.spawn((
                SectorScoped,
                ExpandingRingVfx {
                    origin: msg.position,
                    max_radius: 92.0,
                    elapsed: 0.0,
                    duration: 0.30,
                    color: Color::srgb(3.4, 2.6, 1.4),
                },
            ));
            if settings.screen_shake {
                shake.intensity = shake.intensity.max(10.5);
            }
        }
        let pool_mat = match msg.alien_type {
            AlienType::Juggernaut | AlienType::HiveCarrier => {
                vector_assets.light_pool_purple_mat.clone()
            }
            AlienType::Swarmer | AlienType::Skirmisher | AlienType::Mite | AlienType::Sapper => {
                vector_assets.light_pool_amber_mat.clone()
            }
            AlienType::Sniper => vector_assets.light_pool_crimson_mat.clone(),
            AlienType::AegisWeaver => vector_assets.light_pool_emerald_mat.clone(),
        };
        spawn_impact_light_pool(
            &mut commands,
            &vector_assets,
            pool_mat,
            msg.position,
            if is_heavy { 165.0 } else { 85.0 },
            if is_heavy { 0.48 } else { 0.30 },
            &mut pool_budget,
        );

        let base_shard_count = if is_heavy {
            22
        } else if msg.alien_type == AlienType::Mite {
            10
        } else {
            14
        };
        let shard_count = ((base_shard_count as f32) * vfx_density.scale())
            .round()
            .max(3.0) as usize;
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
        commands.spawn((
            SectorScoped,
            ExpandingRingVfx {
                origin: msg.position,
                max_radius: 60.0,
                elapsed: 0.0,
                duration: 0.26,
                color: Color::srgb(0.35, 2.5, 3.2),
            },
        ));
        let shard_count = ((14.0_f32) * vfx_density.scale()).round().max(3.0) as usize;
        let spawn_count = shard_count.min(debris_budget);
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
        commands.spawn((
            SectorScoped,
            ExpandingRingVfx {
                origin: msg.target_pos,
                max_radius: 42.0,
                elapsed: 0.0,
                duration: 0.32,
                color,
            },
        ));
    }

    // --- 2d. Explicit Structure/Turret Placement & Wave Cleared Bloom Rings ---
    for msg in msgs.structure_placed.read() {
        commands.spawn((
            SectorScoped,
            ExpandingRingVfx {
                origin: msg.position,
                max_radius: 68.0,
                elapsed: 0.0,
                duration: 0.34,
                color: Color::srgb(0.35, 2.9, 2.2),
            },
        ));
    }
    for _ in msgs.wave_cleared.read() {
        if let Some((_, p_pos)) = player_info {
            commands.spawn((
                SectorScoped,
                ExpandingRingVfx {
                    origin: p_pos,
                    max_radius: 160.0,
                    elapsed: 0.0,
                    duration: 0.55,
                    color: Color::srgb(3.2, 2.4, 0.45),
                },
            ));
        }
    }

    // --- 3. Player Hit: Shield-Ripple Arc + Hull-Warning Pulse & Subtle Shake ---
    for msg in msgs.player_hit.read() {
        let (target_entity, origin) =
            player_info.map_or((None, msg.position), |(e, p)| (Some(e), p));
        let hull_radius = ship_hull_def(loadout.active_hull).hit_radius;

        if msg.shield_damage > 0.0 {
            let angle = rng.range(0.0, TAU);
            commands.spawn((
                SectorScoped,
                ShieldRippleVfx {
                    target: target_entity,
                    origin,
                    center_angle: angle,
                    arc_angle: 1.85,
                    base_radius: hull_radius + 10.0,
                    expand_px: 10.0,
                    elapsed: 0.0,
                    duration: 0.20,
                    color: Color::srgb(0.35, 2.8, 3.8),
                },
            ));
        }

        if msg.hp_damage > 0.0 {
            commands.spawn((
                SectorScoped,
                ExpandingRingVfx {
                    origin,
                    max_radius: hull_radius + 28.0,
                    elapsed: 0.0,
                    duration: 0.22,
                    color: Color::srgb(3.4, 0.28, 0.32),
                },
            ));
            if settings.screen_shake {
                shake.intensity = shake.intensity.max(4.5);
            }
        }
    }

    // --- 4. Player Destroyed: Heavy Debris Burst + Double Shockwave + Shake ---
    for msg in msgs.player_destroyed.read() {
        let hull_color = Color::srgb(0.45, 2.4, 3.2);
        commands.spawn((
            SectorScoped,
            ExpandingRingVfx {
                origin: msg.position,
                max_radius: 150.0,
                elapsed: 0.0,
                duration: 0.48,
                color: hull_color,
            },
        ));
        commands.spawn((
            SectorScoped,
            ExpandingRingVfx {
                origin: msg.position,
                max_radius: 96.0,
                elapsed: 0.0,
                duration: 0.34,
                color: Color::srgb(3.6, 1.2, 0.35),
            },
        ));
        let shard_count = ((22.0_f32) * vfx_density.scale()).round().max(3.0) as usize;
        let spawn_count = shard_count.min(debris_budget);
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
        spawn_impact_light_pool(
            &mut commands,
            &vector_assets,
            vector_assets.light_pool_cyan_mat.clone(),
            msg.position,
            190.0,
            0.52,
            &mut pool_budget,
        );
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
                SectorScoped,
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
        commands.spawn((
            SectorScoped,
            ExpandingRingVfx {
                origin: msg.pos,
                max_radius: 55.0,
                elapsed: 0.0,
                duration: 0.28,
                color: Color::srgb(3.2, 1.3, 0.2),
            },
        ));
        spawn_impact_light_pool(
            &mut commands,
            &vector_assets,
            vector_assets.light_pool_amber_mat.clone(),
            msg.pos,
            95.0,
            0.30,
            &mut pool_budget,
        );
    }

    for msg in msgs.emp.read() {
        commands.spawn((
            SectorScoped,
            ExpandingRingVfx {
                origin: msg.pos,
                max_radius: msg.radius,
                elapsed: 0.0,
                duration: 0.45,
                color: Color::srgb(0.3, 2.6, 3.4),
            },
        ));
        spawn_impact_light_pool(
            &mut commands,
            &vector_assets,
            vector_assets.light_pool_cyan_mat.clone(),
            msg.pos,
            220.0,
            0.48,
            &mut pool_budget,
        );
    }

    for msg in msgs.railgun.read() {
        commands.spawn((
            SectorScoped,
            BeamVfx {
                start: msg.start,
                end: msg.end,
                elapsed: 0.0,
                duration: 0.22,
                color: Color::srgb(1.4, 3.0, 3.6),
                jagged: false,
            },
        ));
        if settings.screen_shake {
            shake.intensity = shake.intensity.max(7.0);
        }
    }

    for msg in msgs.mortar.read() {
        commands.spawn((
            SectorScoped,
            ExpandingRingVfx {
                origin: msg.pos,
                max_radius: msg.radius,
                elapsed: 0.0,
                duration: 0.35,
                color: Color::srgb(3.2, 1.1, 0.2),
            },
        ));
        spawn_impact_light_pool(
            &mut commands,
            &vector_assets,
            vector_assets.light_pool_amber_mat.clone(),
            msg.pos,
            150.0,
            0.38,
            &mut pool_budget,
        );
    }

    for msg in msgs.chain.read() {
        commands.spawn((
            SectorScoped,
            BeamVfx {
                start: msg.from,
                end: msg.to,
                elapsed: 0.0,
                duration: 0.2,
                color: Color::srgb(3.2, 2.6, 0.4),
                jagged: true,
            },
        ));
    }

    for msg in msgs.drain.read() {
        commands.spawn((
            SectorScoped,
            BeamVfx {
                start: msg.from,
                end: msg.to,
                elapsed: 0.0,
                duration: 0.22,
                color: Color::srgb(2.2, 0.4, 3.2),
                jagged: false,
            },
        ));
    }

    for msg in msgs.thorns.read() {
        commands.spawn((
            SectorScoped,
            BeamVfx {
                start: msg.from,
                end: msg.to,
                elapsed: 0.0,
                duration: 0.22,
                color: Color::srgb(0.3, 2.8, 3.4),
                jagged: true,
            },
        ));
    }

    for msg in msgs.sector.read() {
        commands.spawn((
            SectorScoped,
            ExpandingRingVfx {
                origin: msg.arrival_pos,
                max_radius: 280.0,
                elapsed: 0.0,
                duration: 0.55,
                color: Color::srgb(0.45, 2.8, 3.6),
            },
        ));
        commands.spawn((
            SectorScoped,
            ExpandingRingVfx {
                origin: msg.arrival_pos,
                max_radius: 190.0,
                elapsed: 0.0,
                duration: 0.42,
                color: Color::srgb(2.2, 0.5, 3.4),
            },
        ));
    }

    for msg in msgs.mine.read() {
        commands.spawn((
            SectorScoped,
            ExpandingRingVfx {
                origin: msg.pos,
                max_radius: msg.radius,
                elapsed: 0.0,
                duration: 0.38,
                color: Color::srgb(3.4, 0.25, 0.30),
            },
        ));
        spawn_impact_light_pool(
            &mut commands,
            &vector_assets,
            vector_assets.light_pool_crimson_mat.clone(),
            msg.pos,
            120.0,
            0.40,
            &mut pool_budget,
        );
    }
}

pub(super) fn spawn_debris_burst(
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
            SectorScoped,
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
