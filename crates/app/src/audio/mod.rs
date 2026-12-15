//! 100% procedural sci-fi PCM WAV synthesizer and polyphony-throttled Bevy 0.20.1 audio plugin.
//!
//! Generates 44.1 kHz, 16-bit mono PCM WAV buffers entirely in memory at `Startup` (zero external
//! audio files) and dispatches one-shot `AudioPlayer` entities gated by `AppSettings.audio`.

use bevy::audio::AudioSource;
use bevy::prelude::*;
use domain::settings::AudioSettings;

use crate::AppSet;

mod synth;
mod systems;

use synth::*;
use systems::{
    play_boss_and_telegraph_audio_system, play_combat_and_world_audio_system,
    play_raid_alert_audio_system, play_ui_audio_system,
};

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
#[cfg(test)]
mod tests {
    use super::*;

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
