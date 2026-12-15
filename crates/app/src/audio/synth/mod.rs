//! Pure mathematical PCM WAV synthesizer (44.1 kHz, 16-bit mono, zero deps).

use std::f32::consts::TAU;

mod abilities;
mod boss;
mod explosions;
mod feedback;
mod weapons;

pub(crate) use abilities::*;
pub(crate) use boss::*;
pub(crate) use explosions::*;
pub(crate) use feedback::*;
pub(crate) use weapons::*;

pub(super) const SAMPLE_RATE: u32 = 44_100;
const SAMPLE_RATE_F: f32 = SAMPLE_RATE as f32;

/// Encodes normalized `[-1.0, 1.0]` mono float samples into a standard 44-byte RIFF/WAVE PCM16 buffer.
#[must_use]
pub(super) fn encode_pcm16_mono_wav(samples: &[f32], sample_rate: u32) -> Vec<u8> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::SoundId;
    use bevy::audio::{AudioSource, Decodable};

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
}
