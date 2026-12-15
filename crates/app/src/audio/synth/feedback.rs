use std::f32::consts::TAU;

use super::{LowPass, NoiseGen, SAMPLE_RATE_F, env_attack_exp, sample_count_ms, saw_wave};

// --- Loot & Warp ---

/// `loot_pickup`: Bright 2-note ascending crystalline chime (`C6 -> G6`, `180ms`).
pub(crate) fn synth_loot_pickup() -> Vec<f32> {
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
pub(crate) fn synth_jump_warp() -> Vec<f32> {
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
pub(crate) fn synth_player_hit() -> Vec<f32> {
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
pub(crate) fn synth_player_respawn() -> Vec<f32> {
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
pub(crate) fn synth_ui_hover() -> Vec<f32> {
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
pub(crate) fn synth_ui_click() -> Vec<f32> {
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
pub(crate) fn synth_ui_success() -> Vec<f32> {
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
pub(crate) fn synth_ui_error() -> Vec<f32> {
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
