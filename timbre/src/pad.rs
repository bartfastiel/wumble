//! A wide, slowly drifting pad of organ flutes, a string machine, glass and a floating bass.
//!
//! Every layer reads precomputed periods. Three detuned readers per tone form an ensemble whose centre is exactly the
//! frequency asked for. A chord spreads over the layers, each of which puts the tones into its own octave.

use crate::math::{exp2, follow, hz_of, midi_of, Noise, TAU};
use crate::BLOCK;

const READERS: usize = 3;
const PERIOD: usize = 2048;
const ROW: usize = PERIOD + 1;
const ZONE_NOTES: usize = 4;
const ZONES: usize = 35;
const PARTIALS_PER_STEP: usize = 12; // how much of a table one preparation step builds
const POOL: usize = 72;
const MAX_SOUNDING: usize = 48; // beyond this the quietest released voice fades away quickly
const SILENT: f32 = 1e-4;
const FADE: f32 = 0.006; // seconds
/// What is left of a pad tone the melody holds as well: the drifting copy would beat against the steady one
const YIELD: f32 = 0.16;
const YIELD_TIME: f32 = 0.08; // seconds

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Bass,
    Flutes,
    Glass,
    Machine,
}
const ROLES: [Role; 4] = [Role::Bass, Role::Flutes, Role::Glass, Role::Machine];

/// One layer: what it sounds like, the octave it plays chords in, how fast it swells and where it stands
struct Layer {
    role: Role,
    low: f32,
    attack: f32,
    pan: f32, // 0 left … 1 right
}

const fn layer(role: Role, low: f32, attack: f32, pan: f32) -> Layer {
    Layer { role, low, attack, pan }
}

const LAYERS: [Layer; 7] = [
    layer(Role::Bass, 28.0, 0.15, 0.31),
    layer(Role::Flutes, 44.0, 0.15, 0.16),
    layer(Role::Flutes, 56.0, 0.15, 0.19),
    layer(Role::Flutes, 56.0, 0.15, 0.79),
    layer(Role::Glass, 80.0, 0.25, 0.31),
    layer(Role::Machine, 67.0, 0.25, 0.08),
    layer(Role::Machine, 67.0, 0.25, 0.92),
];
const COLOUR: usize = 3; // the layer that also plays the seventh
const RELEASE: f32 = 0.45; // short enough that a chord does not blur into the next one

/// Ensemble per kind of layer: constant detuning of the readers, and rate and depth of three slow waves (cents)
struct Ensemble {
    detune: [f32; READERS],
    rate: [f32; 3],
    depth: [f32; 3],
}
const CALM: Ensemble = Ensemble { detune: [-10.5, 1.0, 9.5], rate: [0.26, 0.51, 2.05], depth: [4.5, 4.0, 2.5] };
const LIVELY: Ensemble = Ensemble { detune: [-14.0, 1.0, 13.0], rate: [0.37, 1.83, 5.6], depth: [9.0, 8.0, 5.0] };

impl Role {
    fn ensemble(self) -> &'static Ensemble {
        match self {
            Role::Bass | Role::Flutes => &CALM,
            Role::Glass | Role::Machine => &LIVELY,
        }
    }

    /// Level of partial `n` at `hz`
    fn partial(self, n: usize, hz: f32) -> f32 {
        let order = n as f32;
        let first = |level: f32| if n == 1 { level } else { 1.0 };
        match self {
            Role::Bass => 0.23 / order / (1.0 + (hz / 900.0).powi(2)),
            Role::Glass => 0.025 * first(0.7) * order.powf(-0.6) / (1.0 + (hz / 9500.0).powi(4)),
            Role::Machine => 0.030 * first(0.45) * order.powf(-0.9) / (1.0 + (hz / 3000.0).powi(2)),
            Role::Flutes => {
                const PIPES: [f32; 8] = [1.0, 0.20, 0.018, 0.31, 0.0, 0.01, 0.0, 0.03];
                PIPES.get(n - 1).map_or(0.0, |pipe| 0.052 * pipe * (hz / order / 220.0).powf(-0.35))
            }
        }
    }
}

/// Which hand asks for the tone
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// position of the tone in the chord: root, third, fifth, seventh
    Chord(u32),
    Bass,
}

#[derive(Clone, Copy)]
struct Voice {
    on: bool,
    id: u32,
    layer: usize,
    hz: f32,
    level: f32,
    level_target: f32,
    fading: bool,
    presence: f32, // 1, or on its way to YIELD
    first: f32,    // two one-pole stages: soft start, soft end
    second: f32,
    gain: f32,
    ground: f32,               // the same without yielding, for the sines that carry the bass
    phase: [f32; READERS + 1], // the bass reads four
}

const REST: Voice = Voice {
    on: false,
    id: 0,
    layer: 0,
    hz: 440.0,
    level: 0.0,
    level_target: 0.0,
    fading: false,
    presence: 1.0,
    first: 0.0,
    second: 0.0,
    gain: 0.0,
    ground: 0.0,
    phase: [0.0; READERS + 1],
};

pub struct Pad {
    rate: f32,
    sine: Vec<f32>,
    tables: Vec<f32>, // [role][zone][ROW]
    building: usize,  // the table under construction …
    partial: usize,   // … and its next partial
    waves: [[[f32; 3]; READERS]; LAYERS.len()],
    voices: [Voice; POOL],
    noise: Noise,
}

/// Adds one block of a table read at `hz`, fading from one gain to the other
#[inline(always)]
fn read(out: &mut [f32; BLOCK], table: &[f32], phase: &mut f32, increment: f32, from: f32, to: f32) {
    let step = (to - from) / BLOCK as f32;
    let mut position = *phase;
    let mut gain = from;
    for out in out.iter_mut() {
        let index = position as usize;
        gain += step;
        *out += gain * (table[index] + (table[index + 1] - table[index]) * (position - index as f32));
        position += increment;
        if position >= PERIOD as f32 {
            position -= PERIOD as f32;
        }
    }
    *phase = position;
}

/// Whether two frequencies are the same tone in any octave, whatever the tuning
fn same_tone(a: f32, b: f32) -> bool {
    let octaves = (a / b).log2();
    (octaves - octaves.round()).abs() < 0.04
}

/// The tone in the octave that starts at `low`
fn fold(hz: f32, low: f32) -> f32 {
    let octaves = ((low - 0.5 - midi_of(hz)) / 12.0).ceil();
    hz * octaves.exp2()
}

impl Pad {
    pub fn new(rate: f32) -> Pad {
        let mut noise = Noise(0x2c1b_3c6d);
        let mut waves = [[[0.0; 3]; READERS]; LAYERS.len()];
        waves.iter_mut().flatten().flatten().for_each(|wave| *wave = noise.next().abs());
        Pad {
            rate,
            sine: (0..ROW).map(|i| (TAU * i as f32 / PERIOD as f32).sin()).collect(),
            tables: vec![0.0; ROLES.len() * ZONES * ROW],
            building: 0,
            partial: 1,
            waves,
            voices: [REST; POOL],
            noise,
        }
    }

    /// One small part of the tables, so the audio thread never stalls; true when nothing is left
    pub fn prepare(&mut self) -> bool {
        if self.building == ROLES.len() * ZONES {
            return true;
        }
        let role = ROLES[self.building / ZONES];
        let zone = self.building % ZONES;
        let fundamental = hz_of((zone * ZONE_NOTES + ZONE_NOTES - 1) as f32); // its highest note must not alias
        let row = &mut self.tables[self.building * ROW..(self.building + 1) * ROW];
        for _ in 0..PARTIALS_PER_STEP {
            let n = self.partial;
            let hz = fundamental * n as f32;
            if n > 160 || hz >= 0.4 * self.rate {
                row[PERIOD] = row[0];
                self.building += 1;
                self.partial = 1;
                return false;
            }
            let level = role.partial(n, hz);
            if level >= SILENT {
                // the fundamental starts at 0, in phase with the sine below the bass
                let start = if n == 1 { 0 } else { (self.noise.next().abs() * PERIOD as f32) as usize };
                for (i, value) in row[..PERIOD].iter_mut().enumerate() {
                    *value += level * self.sine[(start + n * i) % PERIOD];
                }
            }
            self.partial += 1;
        }
        false
    }

    pub fn note_on(&mut self, id: u32, part: Part, hz: f32, gain: f32) {
        for (index, layer) in LAYERS.iter().enumerate() {
            let plays = match (part, layer.role) {
                (Part::Bass, role) => role == Role::Bass,
                (Part::Chord(_), Role::Bass) => false,
                (Part::Chord(tone), Role::Glass) => tone == 2,
                (Part::Chord(tone), _) => tone < 3 || index == COLOUR,
            };
            if plays {
                self.start(id, index, fold(hz, layer.low), gain);
            }
        }
    }

    fn start(&mut self, id: u32, layer: usize, hz: f32, level: f32) {
        // a tone that still sounds swells again in phase
        let ringing =
            |v: &Voice| !v.on && !v.fading && v.second >= SILENT && v.layer == layer && (v.hz / hz - 1.0).abs() < 1e-4;
        if let Some(v) = self.voices.iter_mut().find(|v| ringing(v)) {
            *v = Voice { on: true, id, level_target: level, ..*v };
            return;
        }
        let sounding = |v: &Voice| (v.on || v.second >= SILENT) && !v.fading;
        let by_loudness = |a: &Voice, b: &Voice| (a.on, a.gain).partial_cmp(&(b.on, b.gain));
        let order = |a: &Voice, b: &Voice| by_loudness(a, b).unwrap_or(std::cmp::Ordering::Equal);
        if self.voices.iter().filter(|v| sounding(v)).count() >= MAX_SOUNDING {
            if let Some(v) = self.voices.iter_mut().filter(|v| sounding(v)).min_by(|a, b| order(a, b)) {
                *v = Voice { on: false, fading: true, ..*v };
            }
        }
        let phase = std::array::from_fn(|_| self.noise.next().abs() * (PERIOD - 1) as f32);
        if let Some(v) = self.voices.iter_mut().min_by(|a, b| order(a, b)) {
            *v = Voice { on: true, id, layer, hz, level, level_target: level, phase, ..REST };
            if LAYERS[layer].role == Role::Bass {
                v.phase[3] = v.phase[0];
            }
        }
    }

    /// Tones the melody holds step back in the pad, all others stay as they are
    pub fn make_room(&mut self, held: impl Iterator<Item = f32> + Clone) {
        let ease = follow(BLOCK as f32 / self.rate, YIELD_TIME);
        for v in self.voices.iter_mut().filter(|v| v.on || v.second >= SILENT) {
            // the bass is rich enough for its third and fifth partial – fifth and major third – to matter as well
            let partials: &[f32] = if LAYERS[v.layer].role == Role::Bass { &[1.0, 3.0, 5.0] } else { &[1.0] };
            let doubled = held.clone().any(|hz| partials.iter().any(|n| same_tone(hz, n * v.hz)));
            v.presence += (if doubled { YIELD } else { 1.0 } - v.presence) * ease;
        }
    }

    pub fn note_off(&mut self, id: u32) {
        self.voices.iter_mut().filter(|v| v.on && v.id == id).for_each(|v| v.on = false);
    }

    /// Adds one block; false when every voice is silent
    pub fn render(&mut self, left: &mut [f32; BLOCK], right: &mut [f32; BLOCK]) -> bool {
        let dt = BLOCK as f32 / self.rate;
        let mut ratios = [[1.0f32; READERS]; LAYERS.len()];
        for ((waves, ratios), layer) in self.waves.iter_mut().zip(&mut ratios).zip(&LAYERS) {
            let ensemble = layer.role.ensemble();
            for r in 0..READERS {
                let mut cents = ensemble.detune[r];
                for i in 0..3 {
                    waves[r][i] = (waves[r][i] + ensemble.rate[i] * (1.0 + 0.11 * r as f32) * dt).fract();
                    cents += ensemble.depth[i] * (TAU * waves[r][i]).sin();
                }
                ratios[r] = exp2(cents / 1200.0);
            }
        }
        let ease = follow(dt, 0.05);
        let Pad { voices, tables, sine, rate, .. } = self;
        let mut sounding = false;
        for v in voices.iter_mut() {
            if !v.on && v.second < SILENT {
                *v = REST;
                continue;
            }
            sounding = true;
            let layer = &LAYERS[v.layer];
            let speed = match (v.on, v.fading) {
                (_, true) => follow(dt, FADE),
                (true, _) => follow(dt, 0.4 * layer.attack),
                _ => follow(dt, 0.4 * RELEASE),
            };
            v.first += (f32::from(u8::from(v.on)) - v.first) * speed;
            v.second += (v.first - v.second) * speed;
            v.level += (v.level_target - v.level) * ease;
            let from = v.gain;
            let ground = v.ground;
            v.ground = v.second * v.level;
            v.gain = v.ground * v.presence;
            let to = v.gain;

            let mut mono = [0.0; BLOCK];
            let hz = v.hz;
            let increment = |hz: f32| (hz * PERIOD as f32 / *rate).min(PERIOD as f32 * 0.5);
            let role = ROLES.iter().position(|&role| role == layer.role).unwrap_or(0);
            let table = |hz: f32| {
                let zone = (midi_of(hz).round().max(0.0) as usize / ZONE_NOTES).min(ZONES - 1);
                let start = (role * ZONES + zone) * ROW;
                &tables[start..start + ROW]
            };
            if layer.role == Role::Bass {
                // an octave saw above, a sine that floats against the fundamental and one that carries it
                read(&mut mono, table(v.hz), &mut v.phase[0], increment(hz), from, to);
                read(&mut mono, table(2.0 * v.hz), &mut v.phase[1], increment(2.0 * hz + 0.17), 0.58 * from, 0.58 * to);
                read(&mut mono, sine, &mut v.phase[2], increment(hz - 0.17), 0.076 * ground, 0.076 * v.ground);
                read(&mut mono, sine, &mut v.phase[3], increment(hz), 0.115 * ground, 0.115 * v.ground);
            } else {
                let ratios = ratios[v.layer];
                for (phase, ratio) in v.phase.iter_mut().zip(ratios) {
                    read(&mut mono, table(v.hz), phase, increment(hz * ratio), from, to);
                }
            }
            let (to_right, to_left) = (layer.pan * std::f32::consts::FRAC_PI_2).sin_cos();
            for i in 0..BLOCK {
                left[i] += mono[i] * to_left;
                right[i] += mono[i] * to_right;
            }
        }
        sounding
    }
}
