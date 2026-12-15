use std::f32::consts::TAU;

use super::{LowPass, NoiseGen, SAMPLE_RATE_F, env_attack_exp, sample_count_ms};

// --- Explosions ---

/// `explosion_small`: Filtered white-noise burst + low boom (`240ms`).
pub(crate) fn synth_explosion_small() -> Vec<f32> {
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
pub(crate) fn synth_explosion_large() -> Vec<f32> {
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
