use std::f32::consts::TAU;

use super::{
    LowPass, NoiseGen, SAMPLE_RATE_F, env_attack_exp, sample_count_ms, saw_wave, square_wave,
};

/// `raid_klaxon`: Urgent 2-pulse sci-fi command klaxon (`420ms`, dual-harmonic sweep) for critical outpost alerts.
pub(crate) fn synth_raid_klaxon() -> Vec<f32> {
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
pub(crate) fn synth_telegraph_warn() -> Vec<f32> {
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
pub(crate) fn synth_boss_phase_shift() -> Vec<f32> {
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
pub(crate) fn synth_pylon_shatter() -> Vec<f32> {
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
pub(crate) fn synth_boss_defeated() -> Vec<f32> {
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
pub(crate) fn synth_gate_victory() -> Vec<f32> {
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
