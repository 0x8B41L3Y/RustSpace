//! ECS audio routing systems and polyphony-throttled playback dispatch.

use bevy::audio::Volume;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::empire::AlertSeverity;
use domain::models::{AlienType, WeaponEmitterId};
use domain::settings::AudioSettings;
use sim::{
    AlienDestroyedMessage, BossDefeatedMessage, BossLockdownBrokenMessage, BossPhaseChangedMessage,
    BossPylonDestroyedMessage, ChainLightningMessage, DefenseCoreDestroyedMessage,
    DefenseGateVictoryMessage, DefenseWaveClearedMessage, DefenseWaveStartedMessage,
    EmpBurstMessage, EmpireAlertMessage, FleetOrderIssuedMessage, FleetUnitDestroyedMessage,
    HomingRocket, LootCollectedMessage, MineDetonatedMessage, MortarExplodedMessage,
    OutpostRaidStartedMessage, PlayerDashMessage, PlayerDestroyedMessage, PlayerHitMessage,
    PlayerLoadout, PlayerShotMessage, RailgunFiredMessage, RocketExplodedMessage,
    SectorChangedMessage, SectorLiberatedMessage, ShieldDrainMessage,
    StrongholdBarrierBrokenMessage, StrongholdCoreDestroyedMessage,
    StrongholdPylonDestroyedMessage, TelegraphCueMessage, ThornsArcMessage,
    TransitSquadArrivedMessage,
};

use crate::settings::AppSettings;

use super::{AudioCooldowns, SoundId, SynthAudioAssets, UiSoundEvent, drain_any};

/// Plays procedural synth sirens and chimes for base raids and [`EmpireAlertMessage`]s.
pub(super) fn play_raid_alert_audio_system(
    mut commands: Commands,
    time: Res<Time<Real>>,
    settings: Res<AppSettings>,
    assets: Res<SynthAudioAssets>,
    mut cooldowns: ResMut<AudioCooldowns>,
    mut raid_msgs: MessageReader<OutpostRaidStartedMessage>,
    mut alert_msgs: MessageReader<EmpireAlertMessage>,
) {
    let now = time.elapsed_secs();
    let mut play_klaxon = drain_any(&mut raid_msgs);
    let mut play_warning = false;
    let mut play_logistics = false;

    for alert in alert_msgs.read() {
        match alert.severity {
            AlertSeverity::Critical => play_klaxon = true,
            AlertSeverity::Warning => play_warning = true,
            AlertSeverity::Logistics => play_logistics = true,
        }
    }

    if play_klaxon {
        try_play_sound(
            &mut commands,
            &settings.audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::RaidKlaxon,
        );
    } else if play_warning {
        try_play_sound(
            &mut commands,
            &settings.audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::UiError,
        );
    } else if play_logistics {
        try_play_sound(
            &mut commands,
            &settings.audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::UiSuccess,
        );
    }
}
#[derive(SystemParam)]
pub(super) struct BossAudioMessages<'w, 's> {
    telegraph: MessageReader<'w, 's, TelegraphCueMessage>,
    phase: MessageReader<'w, 's, BossPhaseChangedMessage>,
    pylon: MessageReader<'w, 's, BossPylonDestroyedMessage>,
    lockdown: MessageReader<'w, 's, BossLockdownBrokenMessage>,
    defeated: MessageReader<'w, 's, BossDefeatedMessage>,
    victory: MessageReader<'w, 's, DefenseGateVictoryMessage>,
    sh_pylon: MessageReader<'w, 's, StrongholdPylonDestroyedMessage>,
    sh_barrier: MessageReader<'w, 's, StrongholdBarrierBrokenMessage>,
    sh_core: MessageReader<'w, 's, StrongholdCoreDestroyedMessage>,
    liberated: MessageReader<'w, 's, SectorLiberatedMessage>,
}

pub(super) fn play_boss_and_telegraph_audio_system(
    mut commands: Commands,
    time: Res<Time<Real>>,
    settings: Res<AppSettings>,
    assets: Res<SynthAudioAssets>,
    mut cooldowns: ResMut<AudioCooldowns>,
    mut msgs: BossAudioMessages,
) {
    let now = time.elapsed_secs();
    let audio = &settings.audio;

    if drain_any(&mut msgs.telegraph) {
        try_play_sound(
            &mut commands,
            audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::TelegraphWarn,
        );
    }
    if drain_any(&mut msgs.phase) {
        try_play_sound(
            &mut commands,
            audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::BossPhaseShift,
        );
    }
    if drain_any(&mut msgs.pylon)
        | drain_any(&mut msgs.lockdown)
        | drain_any(&mut msgs.sh_pylon)
        | drain_any(&mut msgs.sh_barrier)
    {
        try_play_sound(
            &mut commands,
            audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::PylonShatter,
        );
    }
    if drain_any(&mut msgs.defeated) | drain_any(&mut msgs.sh_core) {
        try_play_sound(
            &mut commands,
            audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::BossDefeated,
        );
    }
    if drain_any(&mut msgs.victory) | drain_any(&mut msgs.liberated) {
        try_play_sound(
            &mut commands,
            audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::GateVictory,
        );
    }
}

#[derive(SystemParam)]
pub(super) struct CombatAudioMessages<'w, 's> {
    shot: MessageReader<'w, 's, PlayerShotMessage>,
    railgun: MessageReader<'w, 's, RailgunFiredMessage>,
    alien_destroyed: MessageReader<'w, 's, AlienDestroyedMessage>,
    rocket_exploded: MessageReader<'w, 's, RocketExplodedMessage>,
    mortar_exploded: MessageReader<'w, 's, MortarExplodedMessage>,
    mine_detonated: MessageReader<'w, 's, MineDetonatedMessage>,
    fleet_destroyed: MessageReader<'w, 's, FleetUnitDestroyedMessage>,
    fleet_order: MessageReader<'w, 's, FleetOrderIssuedMessage>,
    structure_placed: MessageReader<'w, 's, sim::OutpostStructurePlacedMessage>,
    wave_started: MessageReader<'w, 's, DefenseWaveStartedMessage>,
    wave_cleared: MessageReader<'w, 's, DefenseWaveClearedMessage>,
    core_destroyed: MessageReader<'w, 's, DefenseCoreDestroyedMessage>,
    dash: MessageReader<'w, 's, PlayerDashMessage>,
    emp: MessageReader<'w, 's, EmpBurstMessage>,
    chain: MessageReader<'w, 's, ChainLightningMessage>,
    drain: MessageReader<'w, 's, ShieldDrainMessage>,
    thorns: MessageReader<'w, 's, ThornsArcMessage>,
    loot: MessageReader<'w, 's, LootCollectedMessage>,
    sector: MessageReader<'w, 's, SectorChangedMessage>,
    player_hit: MessageReader<'w, 's, PlayerHitMessage>,
    player_destroyed: MessageReader<'w, 's, PlayerDestroyedMessage>,
    transit_arrived: MessageReader<'w, 's, TransitSquadArrivedMessage>,
}

#[derive(SystemParam)]
pub(super) struct CombatAudioResources<'w> {
    time: Res<'w, Time<Real>>,
    settings: Res<'w, AppSettings>,
    assets: Res<'w, SynthAudioAssets>,
    cooldowns: ResMut<'w, AudioCooldowns>,
    loadout: Res<'w, PlayerLoadout>,
}

pub(super) fn play_combat_and_world_audio_system(
    mut commands: Commands,
    res: CombatAudioResources,
    added_rockets: Query<Entity, Added<HomingRocket>>,
    mut msgs: CombatAudioMessages,
) {
    let CombatAudioResources {
        time,
        settings,
        assets,
        mut cooldowns,
        loadout,
    } = res;
    let now = time.elapsed_secs();
    let audio = &settings.audio;

    // 1. Weapons
    let active_emitter = loadout.active_weapon_emitter;
    if drain_any(&mut msgs.shot) {
        match active_emitter {
            WeaponEmitterId::Pulse => {
                try_play_sound(
                    &mut commands,
                    audio,
                    &assets,
                    &mut cooldowns,
                    now,
                    SoundId::LaserPulse,
                );
            }
            WeaponEmitterId::Flak => {
                try_play_sound(
                    &mut commands,
                    audio,
                    &assets,
                    &mut cooldowns,
                    now,
                    SoundId::LaserFlak,
                );
            }
            WeaponEmitterId::Mortar => {
                try_play_sound(
                    &mut commands,
                    audio,
                    &assets,
                    &mut cooldowns,
                    now,
                    SoundId::LaserMortar,
                );
            }
            WeaponEmitterId::Railgun => {
                // Railgun emits `RailgunFiredMessage` in the same frame; handled below.
            }
        }
    }
    if drain_any(&mut msgs.railgun) {
        try_play_sound(
            &mut commands,
            audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::LaserRailgun,
        );
    }

    // 2. Explosions
    let mut small_explosion = false;
    let mut large_explosion = false;
    for destroyed in msgs.alien_destroyed.read() {
        match destroyed.alien_type {
            AlienType::Juggernaut | AlienType::HiveCarrier => large_explosion = true,
            _ => small_explosion = true,
        }
    }
    if drain_any(&mut msgs.rocket_exploded)
        | drain_any(&mut msgs.mortar_exploded)
        | drain_any(&mut msgs.mine_detonated)
        | drain_any(&mut msgs.fleet_destroyed)
    {
        small_explosion = true;
    }

    let player_died = drain_any(&mut msgs.player_destroyed);
    if player_died {
        large_explosion = true;
    }

    if large_explosion {
        try_play_sound(
            &mut commands,
            audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::ExplosionLarge,
        );
    } else if small_explosion {
        try_play_sound(
            &mut commands,
            audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::ExplosionSmall,
        );
    }

    // 3. Abilities
    if !added_rockets.is_empty() {
        try_play_sound(
            &mut commands,
            audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::RocketLaunch,
        );
    }
    if drain_any(&mut msgs.dash) {
        try_play_sound(
            &mut commands,
            audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::DashWarp,
        );
    }
    if drain_any(&mut msgs.fleet_order) {
        try_play_sound(
            &mut commands,
            audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::UiClick,
        );
    }
    if drain_any(&mut msgs.structure_placed)
        | drain_any(&mut msgs.wave_cleared)
        | drain_any(&mut msgs.transit_arrived)
    {
        try_play_sound(
            &mut commands,
            audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::UiSuccess,
        );
    }
    if drain_any(&mut msgs.wave_started) {
        try_play_sound(
            &mut commands,
            audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::JumpWarp,
        );
    }
    if drain_any(&mut msgs.core_destroyed) {
        try_play_sound(
            &mut commands,
            audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::ExplosionLarge,
        );
    }
    if drain_any(&mut msgs.emp) {
        try_play_sound(
            &mut commands,
            audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::EmpBlast,
        );
    }
    if drain_any(&mut msgs.chain) | drain_any(&mut msgs.thorns) {
        try_play_sound(
            &mut commands,
            audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::ElectricZap,
        );
    }
    if drain_any(&mut msgs.drain) {
        try_play_sound(
            &mut commands,
            audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::ShieldDrain,
        );
    }

    // 4. Loot & Warp
    if drain_any(&mut msgs.loot) {
        try_play_sound(
            &mut commands,
            audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::LootPickup,
        );
    }
    let sector_changed = drain_any(&mut msgs.sector);
    if sector_changed && !player_died {
        try_play_sound(
            &mut commands,
            audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::JumpWarp,
        );
    }

    // 5. Damage Alerts & Respawn
    if drain_any(&mut msgs.player_hit) {
        try_play_sound(
            &mut commands,
            audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::PlayerHit,
        );
    }
    if player_died {
        try_play_sound(
            &mut commands,
            audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::PlayerRespawn,
        );
    }
}

pub(super) fn play_ui_audio_system(
    mut commands: Commands,
    time: Res<Time<Real>>,
    settings: Res<AppSettings>,
    assets: Res<SynthAudioAssets>,
    mut cooldowns: ResMut<AudioCooldowns>,
    mut ui_events: MessageReader<UiSoundEvent>,
) {
    let now = time.elapsed_secs();
    let audio = &settings.audio;

    for event in ui_events.read() {
        let sound = match *event {
            UiSoundEvent::Hover => SoundId::UiHover,
            UiSoundEvent::Click => SoundId::UiClick,
            UiSoundEvent::Success => SoundId::UiSuccess,
            UiSoundEvent::Error => SoundId::UiError,
            UiSoundEvent::PreviewCategory(cat) => cat.preview_sound(),
        };
        try_play_sound(&mut commands, audio, &assets, &mut cooldowns, now, sound);
    }
}
fn try_play_sound(
    commands: &mut Commands,
    audio: &AudioSettings,
    assets: &SynthAudioAssets,
    cooldowns: &mut AudioCooldowns,
    now_secs: f32,
    sound: SoundId,
) {
    if !audio.master_enabled || audio.master_volume <= 0.0 {
        return;
    }
    if !sound.category().is_enabled(audio) {
        return;
    }

    let idx = sound as usize;
    if now_secs - cooldowns.last_played[idx] < sound.cooldown_secs() {
        return;
    }
    cooldowns.last_played[idx] = now_secs;

    let volume = (audio.master_volume * sound.mix_gain()).clamp(0.0, 1.0);
    if volume <= 0.0 {
        return;
    }

    commands.spawn((
        AudioPlayer::new(assets.handle(sound)),
        PlaybackSettings::DESPAWN.with_volume(Volume::Linear(volume)),
    ));
}
