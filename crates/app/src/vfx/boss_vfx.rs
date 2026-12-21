//! Boss, stronghold, and major-event VFX spawners.

use bevy::prelude::*;
use bevy::text::FontSize;
use domain::boss::{BossPhase, boss_profile};
use domain::settings::LightPoolMode;
use sim::{
    BossDefeatedMessage, BossLockdownBrokenMessage, BossPhaseChangedMessage,
    BossPylonDestroyedMessage, SectorScoped, StrongholdBarrierBrokenMessage,
    StrongholdCoreDestroyedMessage, StrongholdPylonDestroyedMessage,
};

use crate::camera::CameraShake;
use crate::settings::AppSettings;
use crate::visuals::VectorAssets;

use super::spawners::spawn_debris_burst;
use super::{
    DebrisShardVfx, ExpandingRingVfx, FloatingTextVfx, LightPoolVfx, MAX_ACTIVE_DEBRIS_SHARDS,
    MAX_ACTIVE_LIGHT_POOLS, VfxAssets, VfxRng, spawn_impact_light_pool,
};

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct BossVfxMessages<'w, 's> {
    phase: MessageReader<'w, 's, BossPhaseChangedMessage>,
    pylon: MessageReader<'w, 's, BossPylonDestroyedMessage>,
    lockdown: MessageReader<'w, 's, BossLockdownBrokenMessage>,
    defeated: MessageReader<'w, 's, BossDefeatedMessage>,
    sh_pylon: MessageReader<'w, 's, StrongholdPylonDestroyedMessage>,
    sh_barrier: MessageReader<'w, 's, StrongholdBarrierBrokenMessage>,
    sh_core: MessageReader<'w, 's, StrongholdCoreDestroyedMessage>,
}

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct BossVfxResources<'w> {
    settings: Res<'w, AppSettings>,
    vfx_assets: Res<'w, VfxAssets>,
    vector_assets: Res<'w, VectorAssets>,
    shake: ResMut<'w, CameraShake>,
    rng: ResMut<'w, VfxRng>,
}

pub(super) fn spawn_boss_vfx_system(
    mut commands: Commands,
    res: BossVfxResources,
    pools_q: Query<(), With<LightPoolVfx>>,
    debris_q: Query<(), With<DebrisShardVfx>>,
    mut msgs: BossVfxMessages,
) {
    let BossVfxResources {
        settings,
        vfx_assets,
        vector_assets,
        mut shake,
        mut rng,
    } = res;
    let vfx_density = settings.graphics.vfx_density;
    let mut debris_budget = vfx_density
        .scaled_cap(MAX_ACTIVE_DEBRIS_SHARDS)
        .saturating_sub(debris_q.iter().len());
    let mut pool_budget = if settings.graphics.light_pools != LightPoolMode::Off {
        vfx_density
            .scaled_cap(MAX_ACTIVE_LIGHT_POOLS)
            .saturating_sub(pools_q.iter().len())
    } else {
        0
    };
    for msg in msgs.phase.read() {
        let color = match msg.phase {
            BossPhase::Phase1Pressure => Color::srgb(3.0, 1.8, 0.35),
            BossPhase::Phase2ShieldLockdown => Color::srgb(0.45, 2.8, 3.6),
            BossPhase::Phase3Overdrive => Color::srgb(3.6, 0.35, 0.95),
        };
        let pool_mat = match msg.phase {
            BossPhase::Phase1Pressure => vector_assets.light_pool_amber_mat.clone(),
            BossPhase::Phase2ShieldLockdown => vector_assets.light_pool_cyan_mat.clone(),
            BossPhase::Phase3Overdrive => vector_assets.light_pool_crimson_mat.clone(),
        };
        commands.spawn((
            SectorScoped,
            ExpandingRingVfx {
                origin: msg.pos,
                max_radius: 220.0,
                elapsed: 0.0,
                duration: 0.55,
                color,
            },
        ));
        spawn_impact_light_pool(
            &mut commands,
            &vector_assets,
            pool_mat,
            msg.pos,
            260.0,
            0.58,
            &mut pool_budget,
        );
        let label = match msg.phase {
            BossPhase::Phase1Pressure => "BOSS ENGAGED",
            BossPhase::Phase2ShieldLockdown => "SHIELD LOCKDOWN!",
            BossPhase::Phase3Overdrive => "OVERDRIVE!",
        };
        let start_pos = msg.pos + Vec2::new(0.0, 74.0);
        let text_color = Color::srgb(1.0, 0.86, 0.38);
        commands.spawn((
            SectorScoped,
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

    for msg in msgs.pylon.read() {
        commands.spawn((
            SectorScoped,
            ExpandingRingVfx {
                origin: msg.pos,
                max_radius: 95.0,
                elapsed: 0.0,
                duration: 0.34,
                color: Color::srgb(0.45, 2.9, 3.6),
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
                msg.pos,
                spawn_count,
                1.15,
            );
            debris_budget -= spawn_count;
        }
    }

    for msg in msgs.lockdown.read() {
        commands.spawn((
            SectorScoped,
            ExpandingRingVfx {
                origin: msg.pos,
                max_radius: 260.0,
                elapsed: 0.0,
                duration: 0.58,
                color: Color::srgb(3.4, 2.5, 0.55),
            },
        ));
        if settings.screen_shake {
            shake.intensity = shake.intensity.max(9.0);
        }
        let start_pos = msg.pos + Vec2::new(0.0, 82.0);
        let text_color = Color::srgb(0.45, 0.96, 1.0);
        commands.spawn((
            SectorScoped,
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

    for msg in msgs.defeated.read() {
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
            commands.spawn((
                SectorScoped,
                ExpandingRingVfx {
                    origin: msg.pos,
                    max_radius: radius,
                    elapsed: 0.0,
                    duration: dur,
                    color,
                },
            ));
        }
        let shard_count = ((34.0_f32) * vfx_density.scale()).round().max(4.0) as usize;
        let spawn_count = shard_count.min(debris_budget);
        if spawn_count > 0 {
            spawn_debris_burst(
                &mut commands,
                &vfx_assets,
                vector_assets.juggernaut_mat.clone(),
                &mut rng,
                msg.pos,
                spawn_count,
                1.75,
            );
            debris_budget -= spawn_count;
        }
        if settings.screen_shake {
            shake.intensity = shake.intensity.max(16.0);
        }
        let pool_mat = match msg.profile {
            domain::boss::BossProfileId::AmberOverseer => {
                vector_assets.light_pool_amber_mat.clone()
            }
            domain::boss::BossProfileId::CrimsonLeviathan => {
                vector_assets.light_pool_crimson_mat.clone()
            }
            domain::boss::BossProfileId::GalaxyGateWarden => {
                vector_assets.light_pool_purple_mat.clone()
            }
        };
        spawn_impact_light_pool(
            &mut commands,
            &vector_assets,
            pool_mat,
            msg.pos,
            260.0,
            0.70,
            &mut pool_budget,
        );
    }

    for msg in msgs.sh_pylon.read() {
        commands.spawn((
            SectorScoped,
            ExpandingRingVfx {
                origin: msg.pos,
                max_radius: 105.0,
                elapsed: 0.0,
                duration: 0.36,
                color: Color::srgb(0.45, 2.9, 3.6),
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
                msg.pos,
                spawn_count,
                1.15,
            );
            debris_budget -= spawn_count;
        }
    }

    for msg in msgs.sh_barrier.read() {
        commands.spawn((
            SectorScoped,
            ExpandingRingVfx {
                origin: msg.core_pos,
                max_radius: 260.0,
                elapsed: 0.0,
                duration: 0.56,
                color: Color::srgb(3.4, 2.5, 0.55),
            },
        ));
        if settings.screen_shake {
            shake.intensity = shake.intensity.max(9.0);
        }
    }

    for msg in msgs.sh_core.read() {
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
            commands.spawn((
                SectorScoped,
                ExpandingRingVfx {
                    origin: msg.core_pos,
                    max_radius: radius,
                    elapsed: 0.0,
                    duration: dur,
                    color,
                },
            ));
        }
        let shard_count = ((30.0_f32) * vfx_density.scale()).round().max(4.0) as usize;
        let spawn_count = shard_count.min(debris_budget);
        if spawn_count > 0 {
            spawn_debris_burst(
                &mut commands,
                &vfx_assets,
                vector_assets.juggernaut_mat.clone(),
                &mut rng,
                msg.core_pos,
                spawn_count,
                1.7,
            );
            debris_budget -= spawn_count;
        }
        if settings.screen_shake {
            shake.intensity = shake.intensity.max(15.0);
        }
        let pool_mat = match msg.boss_profile {
            domain::boss::BossProfileId::CrimsonLeviathan => {
                vector_assets.light_pool_crimson_mat.clone()
            }
            _ => vector_assets.light_pool_amber_mat.clone(),
        };
        spawn_impact_light_pool(
            &mut commands,
            &vector_assets,
            pool_mat,
            msg.core_pos,
            240.0,
            0.68,
            &mut pool_budget,
        );
    }
}
