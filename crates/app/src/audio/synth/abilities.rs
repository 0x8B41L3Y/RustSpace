use std::f32::consts::TAU;

use super::{LowPass, NoiseGen, SAMPLE_RATE_F, env_attack_exp, sample_count_ms, square_wave};

// --- Abilities ---

/// `rocket_launch`: Rising filtered noise whoosh (`220ms`).
pub(crate) fn synth_rocket_launch() -> Vec<f32> {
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
pub(crate) fn synth_dash_warp() -> Vec<f32> {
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
pub(crate) fn synth_emp_blast() -> Vec<f32> {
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
pub(crate) fn synth_electric_zap() -> Vec<f32> {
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
pub(crate) fn synth_shield_drain() -> Vec<f32> {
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
