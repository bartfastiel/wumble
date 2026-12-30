//! What a player would notice: tones out of tune, clicks, tones that hang, levels that run away.
use wumble_timbre::{Engine, BLOCK};

const RATE: f32 = 48_000.0;
const PARTS: [u32; 4] = [0, 1, 2, 3];

fn hz(midi: f32) -> f32 {
    440.0 * ((midi - 69.0) / 12.0).exp2()
}

fn engine(rate: f32) -> Engine {
    let mut engine = Engine::new(rate);
    while !engine.prepare() {}
    engine
}

/// Strings plus both sides of the pad
fn play(engine: &mut Engine, blocks: usize) -> Vec<f32> {
    let mut sound = Vec::with_capacity(blocks * BLOCK);
    for _ in 0..blocks {
        engine.render();
        sound.extend((0..BLOCK).map(|i| engine.out[0][i] + engine.out[1][i] + engine.out[2][i]));
    }
    sound
}

fn rms(sound: &[f32]) -> f32 {
    (sound.iter().map(|x| x * x).sum::<f32>() / sound.len() as f32).sqrt()
}

/// Pitch of the fundamental against `hz` in cents, one value per tenth of a second
fn cents(sound: &[f32], hz: f32, rate: f32) -> Vec<f64> {
    let window = (rate / 10.0) as usize;
    let phases: Vec<f64> = sound
        .chunks_exact(window)
        .enumerate()
        .map(|(w, chunk)| {
            let (mut re, mut im) = (0.0, 0.0);
            for (i, x) in chunk.iter().enumerate() {
                let hann = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / window as f64).cos();
                let angle = std::f64::consts::TAU * f64::from(hz) * (w * window + i) as f64 / f64::from(rate);
                re += hann * f64::from(*x) * angle.cos();
                im -= hann * f64::from(*x) * angle.sin();
            }
            im.atan2(re)
        })
        .collect();
    phases
        .windows(2)
        .map(|p| {
            let turn = ((p[1] - p[0]) / std::f64::consts::TAU + 0.5).rem_euclid(1.0) - 0.5;
            1200.0 * (1.0 + turn * 10.0 / f64::from(hz)).log2()
        })
        .collect()
}

#[test]
fn a_bowed_tone_is_centred_on_its_frequency() {
    for rate in [44_100.0, RATE] {
        for midi in [36.0, 48.3, 60.0, 66.86, 79.0, 91.0] {
            let mut engine = engine(rate);
            engine.note_on(0, 1, hz(midi), 1.0, 0);
            play(&mut engine, 200);
            let measured = cents(&play(&mut engine, 2250), hz(midi), rate);
            let mean = measured.iter().sum::<f64>() / measured.len() as f64;
            assert!(mean.abs() < 0.6, "{midi} at {rate}: {mean} cents");
        }
    }
}

#[test]
fn vibrato_stays_within_its_bounds_and_centred() {
    let mut engine = engine(RATE);
    engine.note_on(0, 1, hz(69.0), 1.0, 0);
    engine.shape(1, 0.6, 1.0);
    play(&mut engine, 400);
    let measured = cents(&play(&mut engine, 2250), hz(69.0), RATE);
    let mean = measured.iter().sum::<f64>() / measured.len() as f64;
    assert!(mean.abs() < 1.0, "{mean}");
    assert!(measured.iter().all(|c| c.abs() < 17.0), "{measured:?}");
    assert!(measured.iter().any(|c| c.abs() > 3.0), "vibrato is audible: {measured:?}");
}

#[test]
fn the_pad_drifts_around_the_frequency() {
    for midi in [48.0, 50.0, 53.0] {
        let mut engine = engine(RATE);
        engine.note_on(2, 1, hz(midi), 1.0, 0);
        play(&mut engine, 400);
        // the readers beat against each other: the spectrum's centre of gravity around the fundamental counts
        let sound = play(&mut engine, 7500);
        let power = |c: f32| {
            let f = f64::from(hz(midi) * (c / 1200.0).exp2());
            let (re, im) = sound.iter().enumerate().fold((0.0, 0.0), |(re, im), (i, x)| {
                let angle = std::f64::consts::TAU * f * i as f64 / f64::from(RATE);
                (re + f64::from(*x) * angle.cos(), im + f64::from(*x) * angle.sin())
            });
            re * re + im * im
        };
        let bins: Vec<(f64, f64)> = (-60..=60).map(|c| (f64::from(c) * 0.75, power(c as f32 * 0.75))).collect();
        let centre = bins.iter().map(|(c, p)| c * p).sum::<f64>() / bins.iter().map(|(_, p)| p).sum::<f64>();
        assert!(centre.abs() < 5.0, "{midi}: {centre} cents");
    }
}

#[test]
fn every_part_falls_silent_after_its_release() {
    for part in PARTS {
        let mut engine = engine(RATE);
        engine.note_on(part, 7, hz(55.0), 1.0, 0);
        assert!(rms(&play(&mut engine, 750)[48_000..]) > 0.005, "part {part} sounds");
        engine.note_off(7);
        play(&mut engine, 375 * 9);
        assert!(!engine.render(), "part {part} still runs");
    }
}

#[test]
fn a_storm_of_tones_neither_clicks_nor_overflows() {
    // a glissando, repeated tones and more voices than there are places
    for part in [0, 2] {
        let mut engine = engine(RATE);
        let mut sound = Vec::new();
        for i in 0..160u32 {
            engine.note_on(part, i, hz(48.0 + (i * 7 % 40) as f32), 1.0, 0);
            if i > 5 {
                engine.note_off(i - 6);
            }
            sound.extend(play(&mut engine, 15));
        }
        assert!(sound.iter().all(|x| x.is_finite() && x.abs() < 3.0), "part {part}");
        // a click is a jump of the second difference far beyond what the sound itself contains
        let bend: Vec<f32> = sound.windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).abs()).collect();
        let (typical, worst) = (rms(&bend), bend.iter().copied().fold(0.0, f32::max));
        assert!(worst < 9.0 * typical, "part {part}: {worst} against {typical}");
    }
}

#[test]
fn the_whole_field_and_nonsense_are_playable() {
    for part in PARTS {
        let mut engine = engine(RATE);
        for (i, midi) in (12..=127).step_by(5).enumerate() {
            engine.note_on(part, i as u32, hz(midi as f32), 0.5, i as u32 % 4);
            engine.shape(i as u32, 1.0, 1.0);
            assert!(play(&mut engine, 8).iter().all(|x| x.is_finite()), "part {part}, {midi}");
        }
        for nonsense in [f32::NAN, f32::INFINITY, 0.0, -5.0] {
            engine.note_on(part, 99, nonsense, 1.0, 0);
        }
        engine.note_on(99, 99, 440.0, 1.0, 0);
        assert!(play(&mut engine, 8).iter().all(|x| x.is_finite()));
    }
}

/// Level of one frequency and its close neighbourhood: the pad drifts
fn level(sound: &[f32], hz: f32) -> f64 {
    (-2..=2)
        .map(|k| {
            let step = std::f64::consts::TAU * (f64::from(hz) + f64::from(k)) / f64::from(RATE);
            let (re, im) = sound.iter().enumerate().fold((0.0, 0.0), |(re, im), (i, x)| {
                let (sin, cos) = (step * i as f64).sin_cos();
                (re + f64::from(*x) * cos, im + f64::from(*x) * sin)
            });
            re * re + im * im
        })
        .sum::<f64>()
        .sqrt()
}

const CHORDS: [[u32; 3]; 4] = [[0, 4, 7], [0, 3, 7], [0, 3, 6], [0, 4, 8]];

fn strike(engine: &mut Engine, id: u32, root: u32, chord: [u32; 3]) {
    for (tone, interval) in chord.iter().enumerate() {
        engine.note_on(2, id + tone as u32, hz((48 + root + interval) as f32), 1.0, tone as u32);
    }
}

#[test]
fn the_pad_plays_the_third_it_is_given() {
    for root in 0..12 {
        for chord in CHORDS {
            let mut engine = engine(RATE);
            strike(&mut engine, 0, root, chord);
            play(&mut engine, 200);
            let sound = play(&mut engine, 375);
            // the flutes play each tone between 56 and 67
            let at = |interval: u32| level(&sound, hz((56 + (root + interval + 4) % 12) as f32));
            let (minor, major) = (at(3), at(4));
            let (played, other) = if chord[1] == 3 { (minor, major) } else { (major, minor) };
            assert!(played > 8.0 * other, "root {root} {chord:?}: {played} against {other}");
        }
    }
}

#[test]
fn a_chord_makes_way_for_the_next_one() {
    let mut engine = engine(RATE);
    strike(&mut engine, 0, 0, CHORDS[0]);
    let before = rms(&play(&mut engine, 375)[24_000..]);
    (0..3).for_each(|id| engine.note_off(id));
    play(&mut engine, 263); // 0.7 s
    let after = rms(&play(&mut engine, 38));
    assert!(after < 0.1 * before, "{after} of {before}");
}

/// The step a chord change leaves in the very first sample, against the level: two engines alike, one of them changes
fn steps_at_changes(part: u32, blocks: usize) -> Vec<f32> {
    let mut steps = Vec::new();
    let (mut changing, mut staying) = (engine(RATE), engine(RATE));
    let mut level = 1.0;
    for i in 0..10u32 {
        let change = |engine: &mut Engine| {
            (0..4).for_each(|tone| engine.note_off((4 * i + tone).wrapping_sub(4)));
            for (tone, interval) in [0, 4, 7, 10].iter().enumerate() {
                engine.note_on(part, 4 * i + tone as u32, hz((48 + i * 5 % 12 + interval) as f32), 1.0, tone as u32);
            }
        };
        change(&mut changing);
        let (new, old) = (play(&mut changing, 1), play(&mut staying, 1));
        steps.push((new[0] - old[0]).abs() / level);
        // the other engine catches up: it is rebuilt from the start, so that both are alike again
        staying = engine(RATE);
        for j in 0..=i {
            (0..4).for_each(|tone| staying.note_off((4 * j + tone).wrapping_sub(4)));
            for (tone, interval) in [0, 4, 7, 10].iter().enumerate() {
                staying.note_on(part, 4 * j + tone as u32, hz((48 + j * 5 % 12 + interval) as f32), 1.0, tone as u32);
            }
            play(&mut staying, blocks);
        }
        level = rms(&play(&mut changing, blocks - 1)).max(1e-3);
    }
    steps
}

#[test]
fn quick_chord_changes_do_not_crackle() {
    // more voices than there are places
    for part in [1, 2] {
        for blocks in [20, 50, 100, 200] {
            let steps = steps_at_changes(part, blocks);
            let worst = steps[1..].iter().copied().fold(0.0, f32::max);
            assert!(worst < 0.02, "part {part}, {blocks} blocks: {worst} of the level");
        }
    }
}

/// Loudest against quietest level of one frequency over time, in dB
fn swing(sound: &[f32], hz: f32) -> f64 {
    let levels: Vec<f64> = sound.chunks(4800).map(|part| level(part, hz)).collect();
    let (low, high) = levels.iter().fold((f64::MAX, 0.0f64), |(low, high), &x| (low.min(x), high.max(x)));
    20.0 * (high / low).log10()
}

#[test]
fn a_held_melody_tone_does_not_flicker_against_the_pad() {
    for midi in [48.0, 55.0, 60.0, 64.0, 67.0, 72.0] {
        let held = |with_pad: bool| {
            let mut engine = engine(RATE);
            if with_pad {
                for (tone, interval) in CHORDS[0].iter().enumerate() {
                    engine.note_on(2, tone as u32, hz((48 + interval) as f32), 0.37, tone as u32);
                }
            }
            if with_pad {
                engine.note_on(3, 8, hz(36.0), 0.5, 0);
            }
            engine.note_on(0, 9, hz(midi), 1.0, 0);
            play(&mut engine, 375);
            swing(&play(&mut engine, 375 * 8), hz(midi))
        };
        let (alone, together) = (held(false), held(true));
        assert!(together < alone + 4.0, "{midi}: {together} dB against {alone} dB alone");
    }
}
