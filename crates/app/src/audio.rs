//! 100% procedural sci-fi PCM WAV synthesizer and polyphony-throttled Bevy 0.20.1 audio plugin.
//!
//! Generates 44.1 kHz, 16-bit mono PCM WAV buffers entirely in memory at `Startup` (zero external
//! audio files) and dispatches one-shot `AudioPlayer` entities gated by `AppSettings.audio`.

use std::f32::consts::TAU;

use bevy::audio::{AudioPlayer, AudioSource, PlaybackSettings, Volume};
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

use crate::AppSet;
use crate::settings::AppSettings;

const SAMPLE_RATE: u32 = 44_100;
const SAMPLE_RATE_F: f32 = SAMPLE_RATE as f32;

/// Logical sound categories matching the per-category toggles in `AudioSettings`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioCategory {
    Weapons,
    Explosions,
    Abilities,
    LootAndWarp,
    DamageAlerts,
    Ui,
}

impl AudioCategory {
    #[must_use]
    pub const fn is_enabled(self, audio: &AudioSettings) -> bool {
        match self {
            Self::Weapons => audio.weapons_sfx,
            Self::Explosions => audio.explosions_sfx,
            Self::Abilities => audio.abilities_sfx,
            Self::LootAndWarp => audio.loot_and_warp_sfx,
            Self::DamageAlerts => audio.damage_alerts_sfx,
            Self::Ui => audio.ui_sfx,
        }
    }

    /// Representative sample sound played when a category is toggled ON in Settings.
    #[must_use]
    pub const fn preview_sound(self) -> SoundId {
        match self {
            Self::Weapons => SoundId::LaserPulse,
            Self::Explosions => SoundId::ExplosionSmall,
            Self::Abilities => SoundId::DashWarp,
            Self::LootAndWarp => SoundId::LootPickup,
            Self::DamageAlerts => SoundId::PlayerRespawn,
            Self::Ui => SoundId::UiSuccess,
        }
    }
}

/// Every synthesized procedural sound effect in the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum SoundId {
    LaserPulse = 0,
    LaserFlak = 1,
    LaserRailgun = 2,
    LaserMortar = 3,
    ExplosionSmall = 4,
    ExplosionLarge = 5,
    RocketLaunch = 6,
    DashWarp = 7,
    EmpBlast = 8,
    ElectricZap = 9,
    ShieldDrain = 10,
    LootPickup = 11,
    JumpWarp = 12,
    PlayerHit = 13,
    PlayerRespawn = 14,
    UiHover = 15,
    UiClick = 16,
    UiSuccess = 17,
    UiError = 18,
    RaidKlaxon = 19,
    TelegraphWarn = 20,
    BossPhaseShift = 21,
    PylonShatter = 22,
    BossDefeated = 23,
    GateVictory = 24,
}

impl SoundId {
    const COUNT: usize = 25;

    #[must_use]
    const fn category(self) -> AudioCategory {
        match self {
            Self::LaserPulse | Self::LaserFlak | Self::LaserRailgun | Self::LaserMortar => {
                AudioCategory::Weapons
            }
            Self::ExplosionSmall
            | Self::ExplosionLarge
            | Self::PylonShatter
            | Self::BossDefeated => AudioCategory::Explosions,
            Self::RocketLaunch
            | Self::DashWarp
            | Self::EmpBlast
            | Self::ElectricZap
            | Self::ShieldDrain => AudioCategory::Abilities,
            Self::LootPickup | Self::JumpWarp => AudioCategory::LootAndWarp,
            Self::PlayerHit
            | Self::PlayerRespawn
            | Self::RaidKlaxon
            | Self::TelegraphWarn
            | Self::BossPhaseShift => AudioCategory::DamageAlerts,
            Self::UiHover | Self::UiClick | Self::UiSuccess | Self::UiError | Self::GateVictory => {
                AudioCategory::Ui
            }
        }
    }

    /// Per-sound polyphony cooldown in seconds (`40ms`–`70ms` typical) to prevent clipping/spam.
    #[must_use]
    const fn cooldown_secs(self) -> f32 {
        match self {
            Self::LaserPulse | Self::LaserFlak | Self::ElectricZap | Self::ShieldDrain => 0.045,
            Self::LaserRailgun | Self::LaserMortar | Self::RocketLaunch | Self::PlayerHit => 0.06,
            Self::ExplosionSmall | Self::ExplosionLarge => 0.055,
            Self::DashWarp | Self::EmpBlast | Self::JumpWarp | Self::PlayerRespawn => 0.07,
            Self::LootPickup => 0.05,
            Self::UiHover => 0.045,
            Self::UiClick | Self::UiSuccess | Self::UiError => 0.05,
            Self::RaidKlaxon => 0.25,
            Self::TelegraphWarn => 0.14,
            Self::BossPhaseShift | Self::PylonShatter | Self::BossDefeated | Self::GateVictory => {
                0.10
            }
        }
    }

    /// Relative mix gain before applying `master_volume`.
    #[must_use]
    const fn mix_gain(self) -> f32 {
        match self {
            Self::LaserPulse => 0.55,
            Self::LaserFlak => 0.58,
            Self::LaserRailgun => 0.78,
            Self::LaserMortar => 0.65,
            Self::ExplosionSmall => 0.62,
            Self::ExplosionLarge => 0.82,
            Self::RocketLaunch => 0.55,
            Self::DashWarp => 0.62,
            Self::EmpBlast => 0.78,
            Self::ElectricZap => 0.50,
            Self::ShieldDrain => 0.45,
            Self::LootPickup => 0.58,
            Self::JumpWarp => 0.72,
            Self::PlayerHit => 0.62,
            Self::PlayerRespawn => 0.65,
            Self::UiHover => 0.28,
            Self::UiClick => 0.48,
            Self::UiSuccess => 0.56,
            Self::UiError => 0.54,
            Self::RaidKlaxon => 0.78,
            Self::TelegraphWarn => 0.60,
            Self::BossPhaseShift => 0.76,
            Self::PylonShatter => 0.74,
            Self::BossDefeated => 0.90,
            Self::GateVictory => 0.80,
        }
    }
}

/// UI and Settings preview audio triggers emitted from `crates/app/src/ui/` and `save_io.rs`.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiSoundEvent {
    Hover,
    Click,
    Success,
    Error,
    PreviewCategory(AudioCategory),
}

/// In-memory `AudioSource` handles for all 19 procedurally synthesized sci-fi sounds.
#[derive(Resource)]
pub struct SynthAudioAssets {
    pub laser_pulse: Handle<AudioSource>,
    pub laser_flak: Handle<AudioSource>,
    pub laser_railgun: Handle<AudioSource>,
    pub laser_mortar: Handle<AudioSource>,
    pub explosion_small: Handle<AudioSource>,
    pub explosion_large: Handle<AudioSource>,
    pub rocket_launch: Handle<AudioSource>,
    pub dash_warp: Handle<AudioSource>,
    pub emp_blast: Handle<AudioSource>,
    pub electric_zap: Handle<AudioSource>,
    pub shield_drain: Handle<AudioSource>,
    pub loot_pickup: Handle<AudioSource>,
    pub jump_warp: Handle<AudioSource>,
    pub player_hit: Handle<AudioSource>,
    pub player_respawn: Handle<AudioSource>,
    pub ui_hover: Handle<AudioSource>,
    pub ui_click: Handle<AudioSource>,
    pub ui_success: Handle<AudioSource>,
    pub ui_error: Handle<AudioSource>,
    pub raid_klaxon: Handle<AudioSource>,
    pub telegraph_warn: Handle<AudioSource>,
    pub boss_phase_shift: Handle<AudioSource>,
    pub pylon_shatter: Handle<AudioSource>,
    pub boss_defeated: Handle<AudioSource>,
    pub gate_victory: Handle<AudioSource>,
}

impl SynthAudioAssets {
    #[must_use]
    fn handle(&self, id: SoundId) -> Handle<AudioSource> {
        match id {
            SoundId::LaserPulse => self.laser_pulse.clone(),
            SoundId::LaserFlak => self.laser_flak.clone(),
            SoundId::LaserRailgun => self.laser_railgun.clone(),
            SoundId::LaserMortar => self.laser_mortar.clone(),
            SoundId::ExplosionSmall => self.explosion_small.clone(),
            SoundId::ExplosionLarge => self.explosion_large.clone(),
            SoundId::RocketLaunch => self.rocket_launch.clone(),
            SoundId::DashWarp => self.dash_warp.clone(),
            SoundId::EmpBlast => self.emp_blast.clone(),
            SoundId::ElectricZap => self.electric_zap.clone(),
            SoundId::ShieldDrain => self.shield_drain.clone(),
            SoundId::LootPickup => self.loot_pickup.clone(),
            SoundId::JumpWarp => self.jump_warp.clone(),
            SoundId::PlayerHit => self.player_hit.clone(),
            SoundId::PlayerRespawn => self.player_respawn.clone(),
            SoundId::UiHover => self.ui_hover.clone(),
            SoundId::UiClick => self.ui_click.clone(),
            SoundId::UiSuccess => self.ui_success.clone(),
            SoundId::UiError => self.ui_error.clone(),
            SoundId::RaidKlaxon => self.raid_klaxon.clone(),
            SoundId::TelegraphWarn => self.telegraph_warn.clone(),
            SoundId::BossPhaseShift => self.boss_phase_shift.clone(),
            SoundId::PylonShatter => self.pylon_shatter.clone(),
            SoundId::BossDefeated => self.boss_defeated.clone(),
            SoundId::GateVictory => self.gate_victory.clone(),
        }
    }
}

/// Tracks the last real-time timestamp (seconds) each `SoundId` was triggered.
#[derive(Resource)]
struct AudioCooldowns {
    last_played: [f32; SoundId::COUNT],
}

impl Default for AudioCooldowns {
    fn default() -> Self {
        Self {
            last_played: [f32::NEG_INFINITY; SoundId::COUNT],
        }
    }
}

/// Fully drains a `MessageReader` and returns `true` if at least one message was present.
/// Prevents `.read().next().is_some()` cursor leaks across multi-event ticks.
#[inline]
pub(crate) fn drain_any<M: Message>(reader: &mut MessageReader<M>) -> bool {
    reader.read().count() > 0
}

/// Plays procedural synth sirens and chimes for base raids and [`EmpireAlertMessage`]s.
fn play_raid_alert_audio_system(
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

/// Plugin synthesizing procedural sci-fi WAV assets and routing combat + UI audio triggers.
pub struct ProceduralAudioPlugin;

impl Plugin for ProceduralAudioPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AudioCooldowns>()
            .add_message::<UiSoundEvent>()
            .add_systems(Startup, init_synth_audio_assets)
            .add_systems(
                Update,
                (
                    play_combat_and_world_audio_system,
                    play_boss_and_telegraph_audio_system,
                    play_raid_alert_audio_system,
                    play_ui_audio_system,
                )
                    .chain()
                    .in_set(AppSet::Audio),
            );
    }
}

fn init_synth_audio_assets(mut commands: Commands, mut audio_assets: ResMut<Assets<AudioSource>>) {
    let add_wav = |assets: &mut Assets<AudioSource>, samples: Vec<f32>| -> Handle<AudioSource> {
        let wav = encode_pcm16_mono_wav(&samples, SAMPLE_RATE);
        assets.add(AudioSource { bytes: wav.into() })
    };

    let assets = SynthAudioAssets {
        laser_pulse: add_wav(&mut audio_assets, synth_laser_pulse()),
        laser_flak: add_wav(&mut audio_assets, synth_laser_flak()),
        laser_railgun: add_wav(&mut audio_assets, synth_laser_railgun()),
        laser_mortar: add_wav(&mut audio_assets, synth_laser_mortar()),
        explosion_small: add_wav(&mut audio_assets, synth_explosion_small()),
        explosion_large: add_wav(&mut audio_assets, synth_explosion_large()),
        rocket_launch: add_wav(&mut audio_assets, synth_rocket_launch()),
        dash_warp: add_wav(&mut audio_assets, synth_dash_warp()),
        emp_blast: add_wav(&mut audio_assets, synth_emp_blast()),
        electric_zap: add_wav(&mut audio_assets, synth_electric_zap()),
        shield_drain: add_wav(&mut audio_assets, synth_shield_drain()),
        loot_pickup: add_wav(&mut audio_assets, synth_loot_pickup()),
        jump_warp: add_wav(&mut audio_assets, synth_jump_warp()),
        player_hit: add_wav(&mut audio_assets, synth_player_hit()),
        player_respawn: add_wav(&mut audio_assets, synth_player_respawn()),
        ui_hover: add_wav(&mut audio_assets, synth_ui_hover()),
        ui_click: add_wav(&mut audio_assets, synth_ui_click()),
        ui_success: add_wav(&mut audio_assets, synth_ui_success()),
        ui_error: add_wav(&mut audio_assets, synth_ui_error()),
        raid_klaxon: add_wav(&mut audio_assets, synth_raid_klaxon()),
        telegraph_warn: add_wav(&mut audio_assets, synth_telegraph_warn()),
        boss_phase_shift: add_wav(&mut audio_assets, synth_boss_phase_shift()),
        pylon_shatter: add_wav(&mut audio_assets, synth_pylon_shatter()),
        boss_defeated: add_wav(&mut audio_assets, synth_boss_defeated()),
        gate_victory: add_wav(&mut audio_assets, synth_gate_victory()),
    };

    commands.insert_resource(assets);
}

#[allow(clippy::too_many_arguments)]
fn play_boss_and_telegraph_audio_system(
    mut commands: Commands,
    time: Res<Time<Real>>,
    settings: Res<AppSettings>,
    assets: Res<SynthAudioAssets>,
    mut cooldowns: ResMut<AudioCooldowns>,
    mut telegraph_msgs: MessageReader<TelegraphCueMessage>,
    mut phase_msgs: MessageReader<BossPhaseChangedMessage>,
    mut pylon_msgs: MessageReader<BossPylonDestroyedMessage>,
    mut lockdown_msgs: MessageReader<BossLockdownBrokenMessage>,
    mut defeated_msgs: MessageReader<BossDefeatedMessage>,
    mut victory_msgs: MessageReader<DefenseGateVictoryMessage>,
    mut sh_pylon_msgs: MessageReader<StrongholdPylonDestroyedMessage>,
    mut sh_barrier_msgs: MessageReader<StrongholdBarrierBrokenMessage>,
    mut sh_core_msgs: MessageReader<StrongholdCoreDestroyedMessage>,
    mut liberated_msgs: MessageReader<SectorLiberatedMessage>,
) {
    let now = time.elapsed_secs();
    let audio = &settings.audio;

    if drain_any(&mut telegraph_msgs) {
        try_play_sound(
            &mut commands,
            audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::TelegraphWarn,
        );
    }
    if drain_any(&mut phase_msgs) {
        try_play_sound(
            &mut commands,
            audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::BossPhaseShift,
        );
    }
    if drain_any(&mut pylon_msgs)
        | drain_any(&mut lockdown_msgs)
        | drain_any(&mut sh_pylon_msgs)
        | drain_any(&mut sh_barrier_msgs)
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
    if drain_any(&mut defeated_msgs) | drain_any(&mut sh_core_msgs) {
        try_play_sound(
            &mut commands,
            audio,
            &assets,
            &mut cooldowns,
            now,
            SoundId::BossDefeated,
        );
    }
    if drain_any(&mut victory_msgs) | drain_any(&mut liberated_msgs) {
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
struct CombatAudioMessages<'w, 's> {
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

#[allow(clippy::too_many_arguments)]
fn play_combat_and_world_audio_system(
    mut commands: Commands,
    time: Res<Time<Real>>,
    settings: Res<AppSettings>,
    assets: Res<SynthAudioAssets>,
    mut cooldowns: ResMut<AudioCooldowns>,
    loadout: Res<PlayerLoadout>,
    added_rockets: Query<Entity, Added<HomingRocket>>,
    mut msgs: CombatAudioMessages,
) {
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

fn play_ui_audio_system(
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

// ============================================================================
// Pure Mathematical PCM WAV Synthesizer (44.1 kHz, 16-bit mono, zero deps)
// ============================================================================

/// Encodes normalized `[-1.0, 1.0]` mono float samples into a standard 44-byte RIFF/WAVE PCM16 buffer.
#[must_use]
fn encode_pcm16_mono_wav(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let chunk_size = 36 + data_bytes;
    let byte_rate = sample_rate * 2;
    let block_align: u16 = 2;
    let bits_per_sample: u16 = 16;

    let mut buf = Vec::with_capacity(44 + data_bytes as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&chunk_size.to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16_u32.to_le_bytes());
    buf.extend_from_slice(&1_u16.to_le_bytes()); // PCM
    buf.extend_from_slice(&1_u16.to_le_bytes()); // Mono
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    buf.extend_from_slice(&byte_rate.to_le_bytes());
    buf.extend_from_slice(&block_align.to_le_bytes());
    buf.extend_from_slice(&bits_per_sample.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_bytes.to_le_bytes());

    for &s in samples {
        let clamped = s.clamp(-1.0, 1.0);
        let pcm = (clamped * 32_767.0) as i16;
        buf.extend_from_slice(&pcm.to_le_bytes());
    }
    buf
}

/// Deterministic xorshift32 PRNG returning `[-1.0, 1.0]` white noise (no `rand` dependency).
struct NoiseGen {
    state: u32,
}

impl NoiseGen {
    const fn new(seed: u32) -> Self {
        Self {
            state: if seed == 0 { 0xA5A5_1234 } else { seed },
        }
    }

    fn next_f32(&mut self) -> f32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.state = x;
        // Map u32 to [-1.0, 1.0]
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// Simple one-pole low-pass filter for warm explosions, whooshes, and muffled impacts.
struct LowPass {
    y: f32,
}

impl LowPass {
    const fn new() -> Self {
        Self { y: 0.0 }
    }

    fn process(&mut self, input: f32, cutoff_hz: f32) -> f32 {
        let rc = 1.0 / (TAU * cutoff_hz.max(20.0));
        let dt = 1.0 / SAMPLE_RATE_F;
        let alpha = dt / (rc + dt);
        self.y += alpha * (input - self.y);
        self.y
    }
}

#[inline]
fn sample_count_ms(ms: u32) -> usize {
    ((SAMPLE_RATE as u64 * u64::from(ms)) / 1000) as usize
}

#[inline]
fn saw_wave(phase: f32) -> f32 {
    let frac = (phase / TAU).fract();
    let wrapped = if frac < 0.0 { frac + 1.0 } else { frac };
    wrapped * 2.0 - 1.0
}

#[inline]
fn square_wave(phase: f32) -> f32 {
    if phase.sin() >= 0.0 { 1.0 } else { -1.0 }
}

/// Smooth attack + exponential decay envelope with anti-click fade-out at tail.
#[inline]
fn env_attack_exp(t: f32, dur: f32, attack: f32, decay_rate: f32) -> f32 {
    let a = if attack > 0.0 {
        (t / attack).min(1.0)
    } else {
        1.0
    };
    let tail_fade = ((dur - t) / 0.004).clamp(0.0, 1.0);
    a * (-decay_rate * t).exp() * tail_fade
}

// --- Weapons ---

/// `laser_pulse`: Fast downward frequency sweep (`980 Hz -> 240 Hz`, `90ms`) with subtle saw/sine harmonic.
fn synth_laser_pulse() -> Vec<f32> {
    let n = sample_count_ms(90);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);
    let mut phase = 0.0_f32;

    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        let u = t / dur;
        let freq = 980.0 * (240.0_f32 / 980.0).powf(u);
        phase += TAU * freq / SAMPLE_RATE_F;

        let body = phase.sin() * 0.72 + saw_wave(phase * 1.0) * 0.22 + (phase * 2.0).sin() * 0.10;
        let env = env_attack_exp(t, dur, 0.002, 24.0);
        out.push((body * env * 0.85).clamp(-1.0, 1.0));
    }
    out
}

/// `laser_flak`: Punchy short noise + multi-pitch crack (`110ms`).
fn synth_laser_flak() -> Vec<f32> {
    let n = sample_count_ms(110);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);
    let mut rng = NoiseGen::new(0xF1A4_0011);
    let mut lp = LowPass::new();
    let mut p1 = 0.0_f32;
    let mut p2 = 0.0_f32;

    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        let u = t / dur;
        let f1 = 640.0 - 440.0 * u;
        let f2 = 1320.0 - 900.0 * u;
        p1 += TAU * f1 / SAMPLE_RATE_F;
        p2 += TAU * f2 / SAMPLE_RATE_F;

        let noise = lp.process(rng.next_f32(), 3200.0 - 2000.0 * u);
        let crack = p1.sin() * 0.42 + square_wave(p2) * 0.18 + noise * 0.58;
        let env = env_attack_exp(t, dur, 0.0015, 22.0);
        out.push((crack * env * 0.85).clamp(-1.0, 1.0));
    }
    out
}

/// `laser_railgun`: Deep sub-bass punch (`150 Hz -> 38 Hz`) layered with crisp high-frequency electric crack (`280ms`).
fn synth_laser_railgun() -> Vec<f32> {
    let n = sample_count_ms(280);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);
    let mut rng = NoiseGen::new(0xFA11_0099);
    let mut sub_phase = 0.0_f32;
    let mut zing_phase = 0.0_f32;

    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        let u = t / dur;

        let sub_freq = 150.0 * (38.0_f32 / 150.0).powf(u.powf(0.65));
        sub_phase += TAU * sub_freq / SAMPLE_RATE_F;
        let sub = sub_phase.sin() * env_attack_exp(t, dur, 0.002, 7.5);

        let zing_freq = 2600.0 * (520.0_f32 / 2600.0).powf(u);
        zing_phase += TAU * zing_freq / SAMPLE_RATE_F;
        let crack = (square_wave(zing_phase) * 0.35 + rng.next_f32() * 0.55)
            * env_attack_exp(t, dur, 0.001, 24.0);

        let sample = (sub * 0.78 + crack * 0.55).tanh();
        out.push(sample * 0.92);
    }
    out
}

/// `laser_mortar`: Deep resonant plasma thump (`260 Hz -> 90 Hz`, `180ms`).
fn synth_laser_mortar() -> Vec<f32> {
    let n = sample_count_ms(180);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);
    let mut phase = 0.0_f32;

    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        let u = t / dur;
        let freq = 260.0 * (90.0_f32 / 260.0).powf(u.powf(0.75));
        phase += TAU * freq / SAMPLE_RATE_F;

        let body = phase.sin() * 0.80 + (phase * 1.5).sin() * 0.25;
        let env = env_attack_exp(t, dur, 0.004, 14.0);
        out.push((body * env * 0.90).tanh());
    }
    out
}

// --- Explosions ---

/// `explosion_small`: Filtered white-noise burst + low boom (`240ms`).
fn synth_explosion_small() -> Vec<f32> {
    let n = sample_count_ms(240);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);
    let mut rng = NoiseGen::new(0xE105_1001);
    let mut lp = LowPass::new();
    let mut boom_phase = 0.0_f32;

    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        let u = t / dur;

        let boom_freq = 125.0 * (38.0_f32 / 125.0).powf(u);
        boom_phase += TAU * boom_freq / SAMPLE_RATE_F;
        let boom = boom_phase.sin() * env_attack_exp(t, dur, 0.002, 11.0);

        let noise = lp.process(rng.next_f32(), 1800.0 * (1.0 - 0.78 * u))
            * env_attack_exp(t, dur, 0.002, 12.5);

        out.push(((boom * 0.62 + noise * 0.72) * 1.1).tanh() * 0.88);
    }
    out
}

/// `explosion_large`: Longer, heavier low-pass rumble + crackle (`480ms`).
fn synth_explosion_large() -> Vec<f32> {
    let n = sample_count_ms(480);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);
    let mut rng = NoiseGen::new(0xE105_9999);
    let mut lp_rumble = LowPass::new();
    let mut lp_crackle = LowPass::new();
    let mut sub_phase = 0.0_f32;

    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        let u = t / dur;

        let sub_freq = 92.0 * (26.0_f32 / 92.0).powf(u.powf(0.8));
        sub_phase += TAU * sub_freq / SAMPLE_RATE_F;
        let sub = sub_phase.sin() * env_attack_exp(t, dur, 0.004, 5.2);

        let raw = rng.next_f32();
        let rumble =
            lp_rumble.process(raw, 650.0 * (1.0 - 0.7 * u)) * env_attack_exp(t, dur, 0.005, 5.8);
        let crackle = lp_crackle.process(raw * raw.abs(), 2600.0 * (1.0 - 0.65 * u))
            * env_attack_exp(t, dur, 0.002, 9.0);

        out.push(((sub * 0.68 + rumble * 0.85 + crackle * 0.35) * 1.15).tanh() * 0.92);
    }
    out
}

// --- Abilities ---

/// `rocket_launch`: Rising filtered noise whoosh (`220ms`).
fn synth_rocket_launch() -> Vec<f32> {
    let n = sample_count_ms(220);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);
    let mut rng = NoiseGen::new(0x80C3_2200);
    let mut lp = LowPass::new();
    let mut whine_phase = 0.0_f32;

    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        let u = t / dur;

        let cutoff = 420.0 + 2600.0 * u;
        let whoosh = lp.process(rng.next_f32(), cutoff);
        let whine_freq = 280.0 + 620.0 * u;
        whine_phase += TAU * whine_freq / SAMPLE_RATE_F;

        let env = (u / 0.25).min(1.0) * (1.0 - u).powf(0.85) * ((dur - t) / 0.005).clamp(0.0, 1.0);
        let sample = (whoosh * 0.78 + whine_phase.sin() * 0.22) * env;
        out.push((sample * 1.15).clamp(-1.0, 1.0));
    }
    out
}

/// `dash_warp`: Snappy sci-fi phase-shift sweep (`300 Hz -> 1400 Hz -> 400 Hz`, `160ms`).
fn synth_dash_warp() -> Vec<f32> {
    let n = sample_count_ms(160);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);
    let mut phase = 0.0_f32;

    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        let u = t / dur;
        let freq = if u < 0.42 {
            let k = u / 0.42;
            300.0 + (1400.0 - 300.0) * k * k
        } else {
            let k = (u - 0.42) / 0.58;
            1400.0 + (400.0 - 1400.0) * k
        };
        phase += TAU * freq / SAMPLE_RATE_F;

        let tone = phase.sin() * 0.70 + (phase * 1.5).sin() * 0.25;
        let env = (u / 0.08).min(1.0) * env_attack_exp(t, dur, 0.003, 9.0);
        out.push((tone * env * 0.88).clamp(-1.0, 1.0));
    }
    out
}

/// `emp_blast`: Heavy descending sub-bass drop (`220 Hz -> 35 Hz`) + shimmering high ring (`420ms`).
fn synth_emp_blast() -> Vec<f32> {
    let n = sample_count_ms(420);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);
    let mut sub_phase = 0.0_f32;
    let mut ring_phase = 0.0_f32;

    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        let u = t / dur;

        let sub_freq = 220.0 * (35.0_f32 / 220.0).powf(u.powf(0.6));
        sub_phase += TAU * sub_freq / SAMPLE_RATE_F;
        let sub = sub_phase.sin() * env_attack_exp(t, dur, 0.004, 5.2);

        let ring_freq = 1680.0 - 420.0 * u;
        ring_phase += TAU * ring_freq / SAMPLE_RATE_F;
        let shimmer = (ring_phase.sin() + (ring_phase * 1.333).sin() * 0.5)
            * (0.5 + 0.5 * (TAU * 28.0 * t).sin())
            * env_attack_exp(t, dur, 0.008, 6.8);

        out.push(((sub * 0.76 + shimmer * 0.28) * 1.1).tanh() * 0.90);
    }
    out
}

/// `electric_zap`: Short jagged square-wave crackle (`110ms`, for Arc Chain Lightning & Reactive Thorns).
fn synth_electric_zap() -> Vec<f32> {
    let n = sample_count_ms(110);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);
    let mut rng = NoiseGen::new(0xA4C0_7777);
    let mut phase = 0.0_f32;

    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        let u = t / dur;
        // Rapidly jittered carrier frequency for electric arc texture
        let jitter = rng.next_f32() * 380.0;
        let freq = (1350.0 - 650.0 * u + jitter).max(200.0);
        phase += TAU * freq / SAMPLE_RATE_F;

        let sq = square_wave(phase) * 0.50 + rng.next_f32() * 0.35;
        let env = env_attack_exp(t, dur, 0.001, 20.0);
        out.push((sq * env * 0.78).clamp(-1.0, 1.0));
    }
    out
}

/// `shield_drain`: Smooth rising purple-energy hum (`140ms`, for SAB).
fn synth_shield_drain() -> Vec<f32> {
    let n = sample_count_ms(140);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);
    let mut phase = 0.0_f32;

    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        let u = t / dur;
        let freq = 260.0 + 480.0 * u;
        phase += TAU * freq / SAMPLE_RATE_F;

        let hum = phase.sin() * 0.65 + (phase * 2.0).sin() * 0.25 + (phase * 0.5).sin() * 0.15;
        let trem = 0.75 + 0.25 * (TAU * 36.0 * t).sin();
        let env = (u / 0.18).min(1.0) * (1.0 - u).powf(0.6) * ((dur - t) / 0.005).clamp(0.0, 1.0);
        out.push((hum * trem * env * 0.80).clamp(-1.0, 1.0));
    }
    out
}

// --- Loot & Warp ---

/// `loot_pickup`: Bright 2-note ascending crystalline chime (`C6 -> G6`, `180ms`).
fn synth_loot_pickup() -> Vec<f32> {
    let n = sample_count_ms(180);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);
    let c6 = 1046.50_f32;
    let g6 = 1567.98_f32;
    let split = 0.075_f32;

    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        let mut s = 0.0_f32;

        // First note: C6
        let e1 = env_attack_exp(t, dur, 0.002, 22.0);
        s += ((TAU * c6 * t).sin() * 0.65 + (TAU * c6 * 2.0 * t).sin() * 0.20) * e1;

        // Second note: G6
        if t >= split {
            let t2 = t - split;
            let e2 = env_attack_exp(t2, dur - split, 0.002, 16.0);
            s += ((TAU * g6 * t2).sin() * 0.70 + (TAU * g6 * 2.0 * t2).sin() * 0.18) * e2;
        }

        out.push((s * 0.72).clamp(-1.0, 1.0));
    }
    out
}

/// `jump_warp`: Dramatic sci-fi harmonic sweep (`180 Hz -> 1200 Hz`, `550ms`).
fn synth_jump_warp() -> Vec<f32> {
    let n = sample_count_ms(550);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);
    let mut p1 = 0.0_f32;
    let mut p2 = 0.0_f32;

    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        let u = t / dur;

        let f1 = 180.0 * (1200.0_f32 / 180.0).powf(u.powf(1.2));
        let f2 = f1 * 1.498; // Perfect fifth harmonic
        p1 += TAU * f1 / SAMPLE_RATE_F;
        p2 += TAU * f2 / SAMPLE_RATE_F;

        let chord = p1.sin() * 0.55 + p2.sin() * 0.35 + (p1 * 2.0).sin() * 0.18;
        let shimmer = 0.8 + 0.2 * (TAU * 18.0 * t).sin();
        let attack = (u / 0.15).min(1.0);
        let release = if u > 0.72 {
            ((1.0 - u) / 0.28).max(0.0)
        } else {
            1.0
        };
        out.push((chord * shimmer * attack * release * 0.82).clamp(-1.0, 1.0));
    }
    out
}

// --- Damage Alerts ---

/// `player_hit`: Low muffled impact thud + brief shield ripple ping (`130ms`).
fn synth_player_hit() -> Vec<f32> {
    let n = sample_count_ms(130);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);
    let mut rng = NoiseGen::new(0xD411_0130);
    let mut lp = LowPass::new();
    let mut thud_phase = 0.0_f32;
    let mut ping_phase = 0.0_f32;

    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        let u = t / dur;

        let thud_freq = 140.0 * (45.0_f32 / 140.0).powf(u);
        thud_phase += TAU * thud_freq / SAMPLE_RATE_F;
        let thud = (thud_phase.sin() * 0.75 + lp.process(rng.next_f32(), 420.0) * 0.45)
            * env_attack_exp(t, dur, 0.002, 18.0);

        let ping_freq = 860.0 - 220.0 * u;
        ping_phase += TAU * ping_freq / SAMPLE_RATE_F;
        let ping = ping_phase.sin() * 0.28 * env_attack_exp(t, dur, 0.003, 24.0);

        out.push(((thud + ping) * 0.90).tanh());
    }
    out
}

/// `player_respawn`: Clean 3-note rising boot-up triad (`320ms`).
fn synth_player_respawn() -> Vec<f32> {
    let n = sample_count_ms(320);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);
    // C5 -> E5 -> G5 rising triad
    let notes = [(0.0_f32, 523.25_f32), (0.095, 659.25), (0.19, 783.99)];

    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        let mut s = 0.0_f32;
        for (start, freq) in notes {
            if t >= start {
                let tn = t - start;
                let e = env_attack_exp(tn, dur - start, 0.004, 11.5);
                s += ((TAU * freq * tn).sin() * 0.65 + (TAU * freq * 2.0 * tn).sin() * 0.16) * e;
            }
        }
        out.push((s * 0.65).clamp(-1.0, 1.0));
    }
    out
}

// --- UI ---

/// `ui_hover`: Ultra-short, soft high-tech tick (`18ms`, low gain).
fn synth_ui_hover() -> Vec<f32> {
    let n = sample_count_ms(18);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);
    let mut phase = 0.0_f32;

    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        let u = t / dur;
        let freq = 1850.0 + 350.0 * u;
        phase += TAU * freq / SAMPLE_RATE_F;
        let env = env_attack_exp(t, dur, 0.001, 140.0);
        out.push((phase.sin() * env * 0.45).clamp(-1.0, 1.0));
    }
    out
}

/// `ui_click`: Crisp tactile blip (`45ms`).
fn synth_ui_click() -> Vec<f32> {
    let n = sample_count_ms(45);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);
    let mut phase = 0.0_f32;

    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        let u = t / dur;
        let freq = 1120.0 - 460.0 * u;
        phase += TAU * freq / SAMPLE_RATE_F;
        let body = phase.sin() * 0.75 + (phase * 2.0).sin() * 0.20;
        let env = env_attack_exp(t, dur, 0.001, 55.0);
        out.push((body * env * 0.72).clamp(-1.0, 1.0));
    }
    out
}

/// `ui_success`: Pleasant 2-tone confirmation chime (`160ms`, purchases/upgrades/saves).
fn synth_ui_success() -> Vec<f32> {
    let n = sample_count_ms(160);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);
    let f1 = 783.99_f32; // G5
    let f2 = 1174.66_f32; // D6
    let split = 0.065_f32;

    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        let mut s = (TAU * f1 * t).sin() * env_attack_exp(t, dur, 0.002, 22.0) * 0.60;
        if t >= split {
            let t2 = t - split;
            s += (TAU * f2 * t2).sin() * env_attack_exp(t2, dur - split, 0.002, 16.0) * 0.68;
        }
        out.push((s * 0.78).clamp(-1.0, 1.0));
    }
    out
}

/// `ui_error`: Soft low double-buzz (`150ms`, insufficient credits / MW limit / corrupt import).
fn synth_ui_error() -> Vec<f32> {
    let n = sample_count_ms(150);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);

    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        // Two soft pulses: 0..60ms and 80..150ms
        let pulse_env = if t < 0.060 {
            env_attack_exp(t, 0.060, 0.003, 18.0)
        } else if t >= 0.080 {
            env_attack_exp(t - 0.080, dur - 0.080, 0.003, 18.0)
        } else {
            0.0
        };
        let freq = if t < 0.070 { 210.0_f32 } else { 175.0_f32 };
        let buzz = (TAU * freq * t).sin() * 0.65 + saw_wave(TAU * freq * t) * 0.25;
        out.push((buzz * pulse_env * 0.68).clamp(-1.0, 1.0));
    }
    out
}

/// `raid_klaxon`: Urgent 2-pulse sci-fi command klaxon (`420ms`, dual-harmonic sweep) for critical outpost alerts.
fn synth_raid_klaxon() -> Vec<f32> {
    let n = sample_count_ms(420);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);
    let mut phase = 0.0_f32;

    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        let (active, local_t, pulse_dur) = if t < 0.165 {
            (true, t, 0.165)
        } else if (0.210..0.395).contains(&t) {
            (true, t - 0.210, 0.185)
        } else {
            (false, 0.0, 0.1)
        };

        if !active {
            out.push(0.0);
            continue;
        }

        let u = (local_t / pulse_dur).clamp(0.0, 1.0);
        let freq = 660.0 - 210.0 * u;
        phase += TAU * freq / SAMPLE_RATE_F;
        let carrier =
            phase.sin() * 0.55 + saw_wave(phase * 0.5) * 0.30 + (phase * 1.5).sin() * 0.15;
        let env = env_attack_exp(local_t, pulse_dur.min(dur), 0.006, 6.5);
        out.push((carrier * env * 0.85).clamp(-1.0, 1.0));
    }
    out
}

/// `telegraph_warn`: Crisp rising sci-fi lock-on chirp (`180ms`, `540 Hz -> 1320 Hz`).
fn synth_telegraph_warn() -> Vec<f32> {
    let n = sample_count_ms(180);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);
    let mut phase = 0.0_f32;
    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        let u = t / dur;
        let freq = 540.0 + 780.0 * u * u;
        phase += TAU * freq / SAMPLE_RATE_F;
        let body = phase.sin() * 0.68 + square_wave(phase * 0.5) * 0.22;
        let env = env_attack_exp(t, dur, 0.004, 10.0);
        out.push((body * env * 0.78).clamp(-1.0, 1.0));
    }
    out
}

/// `boss_phase_shift`: Deep sub-bass power surge + resonant sweep (`440ms`).
fn synth_boss_phase_shift() -> Vec<f32> {
    let n = sample_count_ms(440);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);
    let mut phase = 0.0_f32;
    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        let u = t / dur;
        let freq = 110.0 + 330.0 * u;
        phase += TAU * freq / SAMPLE_RATE_F;
        let body = phase.sin() * 0.58 + saw_wave(phase * 0.5) * 0.34;
        let env = env_attack_exp(t, dur, 0.012, 4.8);
        out.push((body * env * 0.86).clamp(-1.0, 1.0));
    }
    out
}

/// `pylon_shatter`: Crystalline glass-shield shatter burst (`260ms`).
fn synth_pylon_shatter() -> Vec<f32> {
    let n = sample_count_ms(260);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);
    let mut noise = NoiseGen::new(0x5A11_7788);
    let mut lp = LowPass::new();
    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        let chime = (TAU * 1080.0 * t).sin() * 0.38 + (TAU * 1620.0 * t).sin() * 0.28;
        let crackle = lp.process(noise.next_f32(), 3200.0) * 0.55;
        let env = env_attack_exp(t, dur, 0.002, 11.5);
        out.push(((chime + crackle) * env * 0.88).clamp(-1.0, 1.0));
    }
    out
}

/// `boss_defeated`: Heavy multi-stage capital ship detonation (`720ms`).
fn synth_boss_defeated() -> Vec<f32> {
    let n = sample_count_ms(720);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);
    let mut noise = NoiseGen::new(0xB055_DEAD);
    let mut lp = LowPass::new();
    let mut phase = 0.0_f32;
    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        let u = t / dur;
        let freq = 140.0 * (38.0_f32 / 140.0).powf(u);
        phase += TAU * freq / SAMPLE_RATE_F;
        let boom = lp.process(noise.next_f32(), 950.0 - 650.0 * u) * 0.72 + phase.sin() * 0.42;
        let env = env_attack_exp(t, dur, 0.005, 3.6);
        out.push((boom * env * 0.94).clamp(-1.0, 1.0));
    }
    out
}

/// `gate_victory`: Uplifting 4-note sci-fi victory arpeggio (`640ms`).
fn synth_gate_victory() -> Vec<f32> {
    let n = sample_count_ms(640);
    let dur = n as f32 / SAMPLE_RATE_F;
    let mut out = Vec::with_capacity(n);
    let notes = [
        (0.0_f32, 523.25_f32),  // C5
        (0.11_f32, 659.25_f32), // E5
        (0.22_f32, 783.99_f32), // G5
        (0.33_f32, 1046.5_f32), // C6
    ];
    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE_F;
        let mut s = 0.0_f32;
        for (start, freq) in notes {
            if t >= start {
                let tn = t - start;
                let e = env_attack_exp(tn, dur - start, 0.005, 6.5);
                s += ((TAU * freq * tn).sin() * 0.62 + (TAU * freq * 2.0 * tn).sin() * 0.18) * e;
            }
        }
        out.push((s * 0.55).clamp(-1.0, 1.0));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::audio::Decodable;

    #[test]
    fn all_synthesized_wavs_have_valid_riff_headers_and_audible_signal() {
        let clips: [(&str, Vec<f32>); SoundId::COUNT] = [
            ("laser_pulse", synth_laser_pulse()),
            ("laser_flak", synth_laser_flak()),
            ("laser_railgun", synth_laser_railgun()),
            ("laser_mortar", synth_laser_mortar()),
            ("explosion_small", synth_explosion_small()),
            ("explosion_large", synth_explosion_large()),
            ("rocket_launch", synth_rocket_launch()),
            ("dash_warp", synth_dash_warp()),
            ("emp_blast", synth_emp_blast()),
            ("electric_zap", synth_electric_zap()),
            ("shield_drain", synth_shield_drain()),
            ("loot_pickup", synth_loot_pickup()),
            ("jump_warp", synth_jump_warp()),
            ("player_hit", synth_player_hit()),
            ("player_respawn", synth_player_respawn()),
            ("ui_hover", synth_ui_hover()),
            ("ui_click", synth_ui_click()),
            ("ui_success", synth_ui_success()),
            ("ui_error", synth_ui_error()),
            ("raid_klaxon", synth_raid_klaxon()),
            ("telegraph_warn", synth_telegraph_warn()),
            ("boss_phase_shift", synth_boss_phase_shift()),
            ("pylon_shatter", synth_pylon_shatter()),
            ("boss_defeated", synth_boss_defeated()),
            ("gate_victory", synth_gate_victory()),
        ];

        for (name, samples) in clips {
            assert!(!samples.is_empty(), "{name} should have samples");
            let peak = samples.iter().map(|s| s.abs()).fold(0.0_f32, f32::max);
            assert!(peak > 0.05, "{name} peak too quiet: {peak}");
            assert!(peak <= 1.0, "{name} clipped above 1.0: {peak}");

            let wav = encode_pcm16_mono_wav(&samples, SAMPLE_RATE);
            assert_eq!(
                wav.len(),
                44 + samples.len() * 2,
                "{name} wav size mismatch"
            );
            assert_eq!(&wav[0..4], b"RIFF", "{name} missing RIFF");
            assert_eq!(&wav[8..12], b"WAVE", "{name} missing WAVE");
            assert_eq!(&wav[12..16], b"fmt ", "{name} missing fmt ");
            assert_eq!(&wav[36..40], b"data", "{name} missing data");

            // Verify Bevy's rodio WAV decoder actually decodes the in-memory AudioSource
            let source = AudioSource { bytes: wav.into() };
            let decoded_count = source.decoder().count();
            assert_eq!(
                decoded_count,
                samples.len(),
                "{name} rodio decoded sample count mismatch"
            );
        }
    }

    #[derive(Message, Clone, Copy)]
    struct DummyAudioMsg;

    #[derive(Resource, Default)]
    struct DrainResults(Vec<bool>);

    #[test]
    fn drain_any_consumes_all_queued_messages_without_leaking_to_next_frame() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<DummyAudioMsg>()
            .init_resource::<DrainResults>()
            .add_systems(
                Update,
                |mut reader: MessageReader<DummyAudioMsg>, mut out: ResMut<DrainResults>| {
                    out.0.push(drain_any(&mut reader));
                },
            );

        // Emit 5 messages in a single frame
        for _ in 0..5 {
            app.world_mut().write_message(DummyAudioMsg);
        }
        app.update();
        // Second frame with no new messages must NOT observe leftover messages
        app.update();

        let results = &app.world().resource::<DrainResults>().0;
        assert_eq!(results, &[true, false]);
    }
}
