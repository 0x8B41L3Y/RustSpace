use std::f32::consts::TAU;

use super::{
    LowPass, NoiseGen, SAMPLE_RATE_F, env_attack_exp, sample_count_ms, saw_wave, square_wave,
};

// --- Weapons ---

/// `laser_pulse`: Fast downward frequency sweep (`980 Hz -> 240 Hz`, `90ms`) with subtle saw/sine harmonic.
pub(crate) fn synth_laser_pulse() -> Vec<f32> {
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
pub(crate) fn synth_laser_flak() -> Vec<f32> {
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
pub(crate) fn synth_laser_railgun() -> Vec<f32> {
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
pub(crate) fn synth_laser_mortar() -> Vec<f32> {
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
