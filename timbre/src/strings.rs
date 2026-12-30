//! A bowed string over the whole field: cello at the bottom, viola in the middle, violin at the top.
//!
//! Additive: every partial has its measured level (string) times the resonance of the body at its frequency. Attack
//! curves per partial, bow noise in bands and a two-stage decay come from the same measurements. The pitch is exactly
//! the frequency asked for; the only motion is a sine vibrato around it, never more than `MAX_VIBRATO` cents.

use crate::math::{exp2, follow, hz_of, midi_of, ramp, turn_of, Noise, DB, TAU};
use crate::tables::{AttackPlace, BodyPlace, Dynamic, Instrument, Place, Tables, NOISE_BANDS, PARTIALS};
use crate::BLOCK;

pub const MAX_VIBRATO: f32 = 15.0; // cents to either side
const STEP: usize = 32; // samples between two control updates
const LANES: usize = 8; // samples the partial loop keeps in registers
const POOL: usize = 16;
const MAX_SOUNDING: usize = 10; // beyond this the oldest released voice fades away quickly
const MAX_PARTIALS: usize = 192;
const TOP_HZ: f32 = 12_000.0;
const BANDS: usize = 11;

const REFERENCE_NOTE: f32 = 48.0;
const REFERENCE_RMS: f32 = 0.14;
/// Level, tilt and curvature of partials beyond the measured ones, per dynamic: value at C4 and slope per semitone
const LEVEL: [(f32, f32); 3] = [(-40.65, 0.6167), (-35.481, 0.6133), (-30.749, 0.5982)];
const TILT: [(f32, f32); 3] = [(1.883, -0.3141), (6.44, -0.2877), (6.893, -0.3004)];
const CURVE: [(f32, f32); 3] = [(-3.363, -0.0386), (-3.995, -0.039), (-3.75, -0.0337)];
const LOWEST_MEASURED: f32 = 36.0;

/// Where one instrument hands over to the next (MIDI)
const CELLO_TO_VIOLA: (f32, f32) = (52.0, 60.0);
const VIOLA_TO_VIOLIN: (f32, f32) = (66.0, 74.0);

/// Formants: centre (log2 Hz), half width (octaves), height (dB)
const FORMANTS: [(f32, f32, f32); 2] = [(10.167_418, 0.7, 3.0), (11.398_744, 0.9, 7.0)];
const FORMANT_TILT: f32 = 2.0; // dB per octave up to the 16th partial

/// The filters of the noise bands overlap; these factors even that out
const NOISE_CALIBRATION: [f32; BANDS] = [1.01, 0.75, 0.66, 1.20, 2.09, 1.82, 1.62, 0.81, 1.84, 2.36, 1.73];
const NOISE_ATTACK_SHARE: f32 = 0.25;

const NATURAL_VIBRATO: f32 = 4.0; // cents, once the note has settled
const VIBRATO_RATE: f32 = 5.4;
const EARLY_DECAY: f32 = 1.84; // seconds for −60 dB at 100 Hz while the bow has just left
const LATE_DECAY: f32 = 1.6;
const FADE: f32 = 0.008;

/// How a note is asked for
#[derive(Clone, Copy)]
pub struct Stroke {
    pub id: u32,
    pub hz: f32,
    pub gain: f32,
    pub dynamics: f32, // 0 pianissimo … 1 fortissimo
}

struct Voice {
    active: bool,
    released: bool,
    fading: bool,
    id: u32,
    age: u32,
    hz: f32,
    note: f32,
    gain: f32,
    gain_target: f32,
    dynamics: f32,
    dynamics_target: f32,
    vibrato_asked: f32,
    attack_seconds: f32,
    attack_from: f32,
    attack_time: f32,
    release_time: f32,
    fade_time: f32,
    bow_left: f32, // seconds until the bow turns
    turn_time: f32,
    turn_dip: f32,
    pressure: f32, // slow wandering of the bow
    phase: f64,
    vibrato_phase: f32,
    vibrato_depth: f32,
    vibrato_time: f32,
    partials: usize,
    level: [f32; MAX_PARTIALS],
    flicker: [f32; MAX_PARTIALS],
    drift: [f32; MAX_PARTIALS],
    cosine: [f32; MAX_PARTIALS],
    sine: [f32; MAX_PARTIALS],
    rms: f32,
    noise: Noise,
    noise_state: [[f32; BANDS]; 4],
    noise_gain: [f32; BANDS],
}

impl Voice {
    fn new(seed: u32) -> Voice {
        Voice {
            active: false,
            released: false,
            fading: false,
            id: 0,
            age: 0,
            hz: 440.0,
            note: 69.0,
            gain: 0.0,
            gain_target: 0.0,
            dynamics: 0.5,
            dynamics_target: 0.5,
            vibrato_asked: 0.0,
            attack_seconds: 0.1,
            attack_from: 0.0,
            attack_time: 0.0,
            release_time: 0.0,
            fade_time: 0.0,
            bow_left: 0.0,
            turn_time: 10.0,
            turn_dip: 0.0,
            pressure: 0.0,
            phase: 0.0,
            vibrato_phase: 0.0,
            vibrato_depth: 0.0,
            vibrato_time: 0.0,
            partials: 0,
            level: [0.0; MAX_PARTIALS],
            flicker: [0.0; MAX_PARTIALS],
            drift: [0.0; MAX_PARTIALS],
            cosine: [0.0; MAX_PARTIALS],
            sine: [0.0; MAX_PARTIALS],
            rms: 0.0,
            noise: Noise(0x9e37_79b9 ^ (seed + 1).wrapping_mul(0x85eb_ca77)),
            noise_state: [[0.0; BANDS]; 4],
            noise_gain: [0.0; BANDS],
        }
    }
}

/// Everything the voices only read
struct Shared {
    rate: f32,
    tables: Tables,
    out_gain: f32,
    /// per MIDI note: correction in dB and the level it leads to
    evenness: [f32; 128],
    steady: [f32; 128],
    log2k: [f32; MAX_PARTIALS],
    flicker: [f32; MAX_PARTIALS],
    drift: [f32; MAX_PARTIALS],
    ring: [f32; MAX_PARTIALS],
    half_time: [f32; 3],
    b0: [f32; BANDS],
    a1: [f32; BANDS],
    a2: [f32; BANDS],
    noise_norm: [f32; BANDS],
}

fn between_notes(table: &[f32; 128], note: f32) -> f32 {
    let x = note.clamp(0.0, 126.99);
    let i = x as usize;
    table[i] + (table[i + 1] - table[i]) * (x - i as f32)
}

/// Formants matter most around C4 to E4; the violin above is bright by itself
fn formant_strength(note: f32) -> f32 {
    0.5 + 0.5 * ramp((note - 43.0) / 15.0) - 0.7 * ramp((note - 64.0) / 14.0)
}

#[inline(always)]
fn formant_db(log2k: f32, log2_hz: f32) -> f32 {
    let mut db = FORMANT_TILT * log2k.min(4.0);
    for (centre, width, height) in FORMANTS {
        let d = (log2_hz - centre) / width;
        let hill = (1.0 - d * d).max(0.0);
        db += height * hill * hill;
    }
    db
}

/// The instrument at a note and, in a handover, the next one with its share
struct Register<'a> {
    first: (&'a Instrument, Place),
    second: Option<(&'a Instrument, Place, f32)>,
}

impl<'a> Register<'a> {
    fn of(tables: &'a Tables, note: f32) -> Register<'a> {
        let single = |i: &'a Instrument| Register { first: (i, i.place(note)), second: None };
        let mixed = |i: &'a Instrument, j: &'a Instrument, (from, to): (f32, f32)| Register {
            first: (i, i.place(note)),
            second: Some((j, j.place(note), (note - from) / (to - from))),
        };
        if note <= CELLO_TO_VIOLA.0 {
            single(&tables.cello)
        } else if note < CELLO_TO_VIOLA.1 {
            mixed(&tables.cello, &tables.viola, CELLO_TO_VIOLA)
        } else if note <= VIOLA_TO_VIOLIN.0 {
            single(&tables.viola)
        } else if note < VIOLA_TO_VIOLIN.1 {
            mixed(&tables.viola, &tables.violin, VIOLA_TO_VIOLIN)
        } else {
            single(&tables.violin)
        }
    }

    fn levels(&self, dynamic: Dynamic) -> [f32; PARTIALS] {
        let mut levels = [0.0; PARTIALS];
        self.first.0.levels(self.first.1, dynamic, &mut levels);
        if let Some((instrument, place, share)) = self.second {
            let mut other = [0.0; PARTIALS];
            instrument.levels(place, dynamic, &mut other);
            levels.iter_mut().zip(other).for_each(|(a, b)| *a += (b - *a) * share);
        }
        levels
    }

    fn noise(&self, dynamic: Dynamic) -> [f32; NOISE_BANDS] {
        let mut noise = [0.0; NOISE_BANDS];
        self.first.0.noise(self.first.1, dynamic, &mut noise);
        if let Some((instrument, place, share)) = self.second {
            let mut other = [0.0; NOISE_BANDS];
            instrument.noise(place, dynamic, &mut other);
            noise.iter_mut().zip(other).for_each(|(a, b)| *a += (b - *a) * share);
        }
        noise
    }

    #[inline(always)]
    fn body_db(&self, place: BodyPlace) -> f32 {
        let db = self.first.0.body_db(place);
        self.second.as_ref().map_or(db, |(instrument, _, share)| db + (instrument.body_db(place) - db) * share)
    }

    #[inline(always)]
    fn body_phase(&self, place: BodyPlace) -> f32 {
        let phase = self.first.0.body_phase(place);
        self.second
            .as_ref()
            .map_or(phase, |(instrument, _, share)| phase + (instrument.body_phase(place) - phase) * share)
    }
}

impl Shared {
    fn new(rate: f32) -> Shared {
        let tables = Tables::unpack();
        let half_time = [tables.half_time(0), tables.half_time(1), tables.half_time(2)];
        let mut shared = Shared {
            rate,
            tables,
            out_gain: 1.0,
            evenness: [0.0; 128],
            steady: [0.0; 128],
            log2k: [0.0; MAX_PARTIALS],
            flicker: [0.0; MAX_PARTIALS],
            drift: [0.0; MAX_PARTIALS],
            ring: [0.0; MAX_PARTIALS],
            half_time,
            b0: [0.0; BANDS],
            a1: [0.0; BANDS],
            a2: [0.0; BANDS],
            noise_norm: [0.0; BANDS],
        };
        for k in 0..MAX_PARTIALS {
            let log2k = ((k + 1) as f32).log2();
            shared.log2k[k] = log2k;
            shared.flicker[k] = (0.15 * (0.6 * log2k).exp2()).min(1.8);
            shared.drift[k] = (0.3 * (0.45 * log2k).exp2()).min(1.1);
            shared.ring[k] = (-0.5 * log2k).exp2();
        }
        for b in 0..BANDS {
            // band-pass filters, two in a row, each peaking at 0 dB
            let low = shared.tables.noise_edges[1 + 2 * b];
            let high = shared.tables.noise_edges[3 + 2 * b].min(TOP_HZ);
            let centre = (low * high).sqrt();
            let q = 0.64 * centre / (high - low);
            let w = TAU * centre / rate;
            let alpha = w.sin() / (2.0 * q);
            let a0 = 1.0 + alpha;
            shared.b0[b] = alpha / a0;
            shared.a1[b] = -2.0 * w.cos() / a0;
            shared.a2[b] = (1.0 - alpha) / a0;
            shared.noise_norm[b] = 1.0 / (std::f32::consts::FRAC_PI_2 * (centre / q) / rate).sqrt();
        }
        shared.out_gain = REFERENCE_RMS / shared.reference_rms();
        shared
    }

    fn extrapolated(note: f32, dynamic: Dynamic) -> (f32, f32, f32) {
        let distance = note.max(LOWEST_MEASURED) - 60.0;
        let at = |table: &[(f32, f32); 3]| {
            let value = |(base, slope): (f32, f32)| base + slope * distance;
            dynamic.between(value(table[dynamic.index]), value(table[dynamic.index + 1]))
        };
        (at(&LEVEL), at(&TILT), at(&CURVE))
    }

    fn reference_rms(&self) -> f32 {
        let (level, tilt, curve) = Self::extrapolated(REFERENCE_NOTE, Dynamic::of(0.5));
        let hz = hz_of(REFERENCE_NOTE);
        let power: f32 = (0..MAX_PARTIALS)
            .take_while(|&k| (k + 1) as f32 * hz < TOP_HZ)
            .map(|k| {
                let lk = self.log2k[k];
                let body = self.tables.cello.body_db(BodyPlace::of(hz.log2() + lk));
                exp2((level + tilt * lk + curve * lk * lk + body) * DB).powi(2)
            })
            .sum();
        (0.5 * power).sqrt()
    }

    /// Evens out the loudness of one note at mezzo-forte
    fn even_out(&mut self, index: usize) {
        let note = index as f32;
        let hz = hz_of(note);
        let register = Register::of(&self.tables, note);
        let levels = register.levels(Dynamic { index: 1, share: 0.0 });
        let strength = formant_strength(note);
        let power: f32 = (0..PARTIALS)
            .take_while(|&k| (k + 1) as f32 * hz < TOP_HZ)
            .map(|k| {
                let log2_hz = hz.log2() + self.log2k[k];
                let db = levels[k]
                    + register.body_db(BodyPlace::of(log2_hz))
                    + strength * formant_db(self.log2k[k], log2_hz);
                (self.out_gain * exp2(db * DB)).powi(2)
            })
            .sum();
        // the very highest notes have no partial below the ceiling
        let rms = (0.5 * power).sqrt().max(1e-6);
        // the melody must stay above its chords up to the top of the field, so high notes are not taken back
        let wanted = REFERENCE_RMS;
        self.evenness[index] = (0.85 * (wanted / rms).log2() / DB).clamp(-18.0, 18.0);
        self.steady[index] = rms * exp2(self.evenness[index] * DB);
    }

    /// Turns the pointer of the fundamental from partial to partial and sums them, `LANES` samples at a time
    #[inline(always)]
    fn sum_partials(
        voice: &Voice,
        count: usize,
        from: &[(f32, f32); MAX_PARTIALS],
        turn: &[(f32, f32); STEP],
    ) -> [f32; STEP] {
        let mut out = [0.0; STEP];
        let inverse = 1.0 / STEP as f32;
        for start in (0..STEP).step_by(LANES) {
            let c: [f32; LANES] = std::array::from_fn(|l| turn[start + l].0);
            let s: [f32; LANES] = std::array::from_fn(|l| turn[start + l].1);
            let share: [f32; LANES] = std::array::from_fn(|l| (start + l + 1) as f32 * inverse);
            let mut re = [1.0f32; LANES];
            let mut im = [0.0f32; LANES];
            let mut sum = [0.0f32; LANES];
            for k in 0..count {
                let (c0, s0) = from[k];
                let (dc, ds) = (voice.cosine[k] - c0, voice.sine[k] - s0);
                for l in 0..LANES {
                    let r = re[l] * c[l] - im[l] * s[l];
                    let i = re[l] * s[l] + im[l] * c[l];
                    re[l] = r;
                    im[l] = i;
                    sum[l] += (c0 + dc * share[l]) * i + (s0 + ds * share[l]) * r;
                }
            }
            out[start..start + LANES].copy_from_slice(&sum);
        }
        out
    }

    /// Seconds the bow lasts in one direction: louder needs more of it
    fn bow_length(dynamics: f32, noise: &mut Noise) -> f32 {
        (3.0 + 10.0 * (1.0 - dynamics) * (1.0 - dynamics)) * (0.85 + 0.15 * noise.next())
    }

    fn render(&self, voice: &mut Voice, rate_wander: f32, out: &mut [f32]) {
        let dt = STEP as f32 / self.rate;
        let v = voice;

        // --- pitch: the exact frequency and a sine around it
        v.vibrato_time += dt;
        let height = ((v.note - 54.0) / 18.0).clamp(-1.0, 1.5);
        let (depth, rate) =
            if height < 0.0 { (1.0 - 0.3 * height, 0.4 * height) } else { (1.0 - 0.25 * height, 0.6 * height) };
        let natural = NATURAL_VIBRATO * depth * ramp((v.vibrato_time - 0.18) / 0.5);
        let mut asked = natural.max(v.vibrato_asked * MAX_VIBRATO).min(MAX_VIBRATO);
        if v.released {
            asked = 0.0; // the hand comes to rest
        }
        v.vibrato_depth += (asked - v.vibrato_depth) * follow(dt, 0.12);
        v.vibrato_phase = (v.vibrato_phase + (VIBRATO_RATE + rate + rate_wander) * dt).fract();
        let cents = v.vibrato_depth * (TAU * v.vibrato_phase).sin();
        let hz = v.hz * exp2(cents / 1200.0);
        let log2_body = v.hz.log2() + 0.4 * cents / 1200.0; // the resonances are broad: part of the motion is enough

        // --- the bow
        v.dynamics += (v.dynamics_target - v.dynamics) * follow(dt, 0.03);
        let keep = (-dt / 0.4).exp();
        v.pressure = v.pressure * keep + 0.5 * (1.0 - keep * keep).sqrt() * v.noise.bell();
        v.attack_time += dt;
        v.turn_time += dt;
        if v.released {
            v.release_time += dt;
        } else {
            v.bow_left -= dt;
            if v.bow_left <= 0.0 {
                v.bow_left = Self::bow_length(v.dynamics, &mut v.noise);
                v.turn_time = 0.0;
                v.turn_dip = 0.06 + 0.03 * v.noise.next();
            }
        }
        let mut overall = 1.0 - v.turn_dip * (-v.turn_time / 0.05).exp();
        if v.fading {
            v.fade_time += dt;
            overall *= (-v.fade_time / FADE).exp();
        }
        // the hair takes hold of the string over some milliseconds: no step in the first sample
        let grip = if v.attack_from > 0.0 { 0.006 } else { 0.02 };
        if v.attack_time < grip {
            overall *= 0.5 - 0.5 * (std::f32::consts::PI * v.attack_time / grip).cos();
        }

        // --- where every partial wants to be at the end of this step
        let dynamic = Dynamic::of(v.dynamics);
        let register = Register::of(&self.tables, v.note);
        let levels = register.levels(dynamic);
        let (far_level, far_tilt, far_curve) = Self::extrapolated(v.note, dynamic);
        let evenness = between_notes(&self.evenness, v.note);
        let strength = formant_strength(v.note);
        let place = |d: usize| AttackPlace::of(v.attack_time * self.half_time[d] / v.attack_seconds);
        let (soft, loud) = (place(dynamic.index), place(dynamic.index + 1));
        let (early, late) = (v.release_time.min(0.15), (v.release_time - 0.15).max(0.0));
        let keep_fast = (-dt / 0.06).exp();
        let keep_slow = (-dt / 0.6).exp();
        let new_fast = (1.0 - keep_fast * keep_fast).sqrt();
        let new_slow = (1.0 - keep_slow * keep_slow).sqrt();
        let count = ((TOP_HZ / hz) as usize).clamp(1, MAX_PARTIALS);
        let mut wanted = [0.0f32; MAX_PARTIALS];
        let mut turns = [(0.0f32, 0.0f32); MAX_PARTIALS];
        let mut power = 0.0;
        let mut loudest = 0.0f32;
        for k in 0..count {
            let lk = self.log2k[k];
            let log2_hz = log2_body + lk;
            let body = BodyPlace::of(log2_hz);
            let string = if k < PARTIALS { levels[k] } else { far_level + far_tilt * lk + far_curve * lk * lk };
            v.flicker[k] = v.flicker[k] * keep_fast + new_fast * self.flicker[k] * v.noise.bell();
            v.drift[k] = v.drift[k] * keep_slow + new_slow * self.drift[k] * v.noise.bell();
            let mut db = string
                + register.body_db(body)
                + evenness
                + strength * formant_db(lk, log2_hz)
                + v.pressure * (0.8 + 0.2 * lk)
                + v.flicker[k]
                + v.drift[k];
            if v.released {
                // high partials die first; after 150 ms the string rings on by itself
                let fast = EARLY_DECAY * exp2(-0.6 * (log2_hz - 6.644));
                let slow = (LATE_DECAY * self.ring[k]).max(0.15);
                db -= 60.0 * (early / fast + late / slow);
            }
            let risen = dynamic
                .between(self.tables.attack(dynamic.index, k, soft), self.tables.attack(dynamic.index + 1, k, loud))
                .min(1.0);
            let amplitude = self.out_gain * exp2(db * DB) * (v.attack_from + (1.0 - v.attack_from) * risen) * overall;
            wanted[k] = amplitude;
            turns[k] = turn_of(register.body_phase(body));
            power += amplitude * amplitude;
            loudest = loudest.max(amplitude);
        }
        // partials 80 dB below the loudest are not worth their time
        let mut heard = count;
        while heard > 1 && wanted[heard - 1] < loudest * 1e-4 && v.level[heard - 1] < loudest * 1e-4 {
            heard -= 1;
        }

        // --- oscillators
        let mut turn = [(0.0f32, 0.0f32); STEP];
        let increment = f64::from(hz / self.rate);
        for sample in &mut turn {
            v.phase = (v.phase + increment).fract();
            let (s, c) = (TAU * v.phase as f32).sin_cos();
            *sample = (c, s);
        }
        let running = heard.max(v.partials);
        let ease = follow(dt, 0.004);
        let mut from = [(0.0f32, 0.0f32); MAX_PARTIALS];
        for k in 0..running {
            from[k] = (v.cosine[k], v.sine[k]);
            let level = if k < heard { wanted[k] } else { 0.0 };
            v.cosine[k] += (level * turns[k].0 - v.cosine[k]) * ease;
            v.sine[k] += (level * turns[k].1 - v.sine[k]) * ease;
            v.level[k] = level;
        }
        let tone = Self::sum_partials(v, running, &from, &turn);
        for k in heard..running {
            if v.cosine[k].abs() + v.sine[k].abs() < 1e-7 {
                v.cosine[k] = 0.0;
                v.sine[k] = 0.0;
            }
        }
        v.partials = (0..running).rev().find(|&k| v.cosine[k] != 0.0 || v.sine[k] != 0.0).map_or(0, |k| k + 1);
        let rms = (0.5 * power).sqrt();

        // --- the bow's noise, relative to the tone, stronger while the note speaks
        let mut reference = rms * (1.0 - (-v.attack_time / 0.012).exp());
        if v.released {
            reference *= (-v.release_time / 0.03).exp();
        }
        let speaking = (-v.attack_time / (0.5 * v.attack_seconds + 0.03)).exp().max(0.25 * (-v.turn_time / 0.05).exp());
        let sustained = register.noise(dynamic);
        let mut gain = [0.0; BANDS];
        for (b, gain) in gain.iter_mut().enumerate() {
            let mut band = 0.0;
            for a in [1 + 2 * b, 2 + 2 * b] {
                let at = |table: &[f32]| {
                    dynamic
                        .between(table[dynamic.index * NOISE_BANDS + a], table[(dynamic.index + 1) * NOISE_BANDS + a])
                };
                let extra = (at(&self.tables.noise_attack) - at(&self.tables.noise_sustain)).clamp(0.0, 6.0);
                band += exp2((sustained[a] + NOISE_ATTACK_SHARE * extra * speaking) * DB).powi(2);
            }
            *gain = band.sqrt() * NOISE_CALIBRATION[b] * 1.155 * reference * self.noise_norm[b];
        }
        let gain_from = v.gain;
        v.gain += (v.gain_target - v.gain) * follow(dt, 0.01);
        for (i, out) in out[..STEP].iter_mut().enumerate() {
            let share = (i + 1) as f32 / STEP as f32;
            let white = v.noise.next() * 1.732_051;
            let mut hiss = 0.0;
            for b in 0..BANDS {
                let input = white * (v.noise_gain[b] + (gain[b] - v.noise_gain[b]) * share);
                let first = self.b0[b] * input + v.noise_state[0][b];
                v.noise_state[0][b] = v.noise_state[1][b] - self.a1[b] * first;
                v.noise_state[1][b] = -self.b0[b] * input - self.a2[b] * first;
                let second = self.b0[b] * first + v.noise_state[2][b];
                v.noise_state[2][b] = v.noise_state[3][b] - self.a1[b] * second;
                v.noise_state[3][b] = -self.b0[b] * first - self.a2[b] * second;
                hiss += second;
            }
            // the string's period pulses through the noise
            *out += (tone[i] + hiss * (0.8 + 0.2 * (1.0 + turn[i].0))) * (gain_from + (v.gain - gain_from) * share);
        }
        v.noise_gain = gain;
        v.rms = rms;
        if v.released && v.release_time > 0.05 && rms < 1e-5 {
            v.active = false;
        }
    }
}

pub struct Strings {
    shared: Shared,
    voices: Vec<Voice>,
    prepared: usize, // notes whose loudness is evened out
    clock: u32,
    wander: f32,
    noise: Noise,
}

impl Strings {
    pub fn new(rate: f32) -> Strings {
        Strings {
            shared: Shared::new(rate),
            voices: (0..POOL).map(|i| Voice::new(i as u32)).collect(),
            prepared: 0,
            clock: 0,
            wander: 0.0,
            noise: Noise(0x1234_5678),
        }
    }

    /// One small part of the preparation, so the audio thread never stalls; true when nothing is left
    pub fn prepare(&mut self) -> bool {
        for _ in 0..4 {
            if self.prepared == 128 {
                return true;
            }
            self.shared.even_out(self.prepared);
            self.prepared += 1;
        }
        false
    }

    pub fn note_on(&mut self, stroke: Stroke) {
        self.clock += 1;
        let voice = self.voice_for(stroke.hz);
        let Strings { shared, voices, clock, .. } = self;
        let v = &mut voices[voice];
        let note = midi_of(stroke.hz);
        if v.active {
            // the bow returns to a string that still rings: from what is there
            let steady = between_notes(&shared.steady, v.note);
            v.attack_from = (v.rms / steady).clamp(0.0, 1.0);
        } else {
            let noise = v.noise.0;
            *v = Voice::new(0);
            v.noise = Noise(noise);
            v.dynamics = stroke.dynamics;
            v.gain = stroke.gain;
        }
        v.active = true;
        v.released = false;
        v.fading = false;
        v.id = stroke.id;
        v.age = *clock;
        v.hz = stroke.hz;
        v.note = note;
        v.gain_target = stroke.gain;
        v.dynamics_target = stroke.dynamics;
        v.vibrato_asked = 0.0;
        v.vibrato_time = 0.0;
        // low strings speak more slowly, high ones as fast as a violin
        let height = ramp((note - 43.0) / 29.0);
        let bite = 0.1f32.powf(0.25 + 0.6 * stroke.dynamics);
        v.attack_seconds = 0.02 - 0.008 * height + (0.35 - 0.17 * height) * bite;
        v.attack_time = 0.0;
        v.release_time = 0.0;
        v.turn_time = 10.0;
        v.bow_left = Shared::bow_length(stroke.dynamics, &mut v.noise);
    }

    /// The same pitch still ringing, otherwise a silent voice; too many at once and the oldest ones make room
    fn voice_for(&mut self, hz: f32) -> usize {
        let same = |v: &Voice| v.active && v.released && !v.fading && (v.hz / hz - 1.0).abs() < 1e-4;
        if let Some(index) = self.voices.iter().position(same) {
            return index;
        }
        if self.voices.iter().filter(|v| v.active && !v.fading).count() >= MAX_SOUNDING {
            let oldest = self.voices.iter_mut().filter(|v| v.active && !v.fading).min_by_key(|v| (!v.released, v.age));
            if let Some(v) = oldest {
                v.released = true;
                v.fading = true;
                v.fade_time = 0.0;
            }
        }
        let quiet = |v: &Voice| (v.active, if v.fading { v.rms * (-v.fade_time / FADE).exp() } else { f32::MAX });
        let index = (0..POOL)
            .min_by(|&a, &b| {
                quiet(&self.voices[a]).partial_cmp(&quiet(&self.voices[b])).unwrap_or(std::cmp::Ordering::Equal)
            })
            .unwrap_or(0);
        self.voices[index].active = false;
        index
    }

    /// Frequencies of the tones under the bow
    pub fn held(&self) -> impl Iterator<Item = f32> + Clone + '_ {
        self.voices.iter().filter(|v| v.active && !v.released).map(|v| v.hz)
    }

    pub fn note_off(&mut self, id: u32) {
        for v in self.voices.iter_mut().filter(|v| v.active && !v.released && v.id == id) {
            v.released = true;
            v.release_time = 0.0;
        }
    }

    pub fn shape(&mut self, id: u32, dynamics: f32, vibrato: f32) {
        for v in self.voices.iter_mut().filter(|v| v.active && !v.released && v.id == id) {
            v.dynamics_target = dynamics.clamp(0.0, 1.0);
            v.vibrato_asked = vibrato.clamp(0.0, 1.0);
        }
    }

    /// Adds one block; false when every voice is silent
    pub fn render(&mut self, out: &mut [f32; BLOCK]) -> bool {
        if self.voices.iter().all(|v| !v.active) {
            return false;
        }
        for step in out.as_chunks_mut::<STEP>().0 {
            let dt = STEP as f32 / self.shared.rate;
            self.wander += (self.noise.next() * 0.6 - self.wander) * dt * 2.0;
            for v in self.voices.iter_mut().filter(|v| v.active) {
                self.shared.render(v, self.wander, step);
            }
        }
        true
    }
}
