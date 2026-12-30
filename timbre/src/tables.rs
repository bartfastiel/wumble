//! The measured tables of the bowed string (tables/README.md), unpacked once.

const PACKED: &[u8] = include_bytes!("../tables/strings.bin");

pub const DYNAMICS: usize = 3; // pp, mf, ff
pub const NOTES: usize = 46;
pub const PARTIALS: usize = 64;
pub const NOISE_BANDS: usize = 25;
pub const ENVELOPES: usize = 16;
pub const ENVELOPE_STEPS: usize = 100;
pub const ENVELOPE_STEP: f32 = 0.004; // seconds
const BODY_POINTS: usize = 402;
const BODY_LOW_LOG2: f32 = 5.321_928; // 40 Hz
const BODY_PER_OCTAVE: f32 = 48.0;

/// One measured instrument: its string (levels per note) times its body (one curve for all notes)
pub struct Instrument {
    low_note: f32,
    body_db: Vec<f32>,
    /// radians, unwrapped: neighbours may lie more than half a turn apart, so the angle is what is interpolated
    body_phase: Vec<f32>,
    levels: Vec<f32>,
    noise: Vec<f32>,
}

/// A place between two measured notes
#[derive(Clone, Copy)]
pub struct Place {
    note: usize,
    share: f32,
}

/// A place between two measured dynamics
#[derive(Clone, Copy)]
pub struct Dynamic {
    pub index: usize,
    pub share: f32,
}

impl Dynamic {
    pub fn of(dynamics: f32) -> Dynamic {
        let x = 2.0 * dynamics;
        let index = usize::from(x >= 1.0);
        Dynamic { index, share: (x - index as f32).min(1.0) }
    }

    pub fn between(self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.share
    }
}

/// A place on the body curve
#[derive(Clone, Copy)]
pub struct BodyPlace(usize, f32);

impl BodyPlace {
    #[inline(always)]
    pub fn of(log2_hz: f32) -> BodyPlace {
        let x = ((log2_hz - BODY_LOW_LOG2) * BODY_PER_OCTAVE).clamp(0.0, BODY_POINTS as f32 - 1.001);
        let i = x as usize;
        BodyPlace(i, x - i as f32)
    }
}

impl Instrument {
    pub fn place(&self, note: f32) -> Place {
        let x = (note - self.low_note).clamp(0.0, NOTES as f32 - 1.001);
        Place { note: x as usize, share: x - x.floor() }
    }

    fn blend(table: &[f32], width: usize, place: Place, dynamic: Dynamic, out: &mut [f32]) {
        let row = |d: usize, n: usize| {
            let from = (d * NOTES + n) * width;
            &table[from..from + width]
        };
        let (d, n) = (dynamic.index, place.note);
        let rows = [row(d, n), row(d, n + 1), row(d + 1, n), row(d + 1, n + 1)];
        let (t, s) = (dynamic.share, place.share);
        let weights = [(1.0 - t) * (1.0 - s), (1.0 - t) * s, t * (1.0 - s), t * s];
        for (k, value) in out[..width].iter_mut().enumerate() {
            *value = rows.iter().zip(weights).map(|(row, weight)| row[k] * weight).sum();
        }
    }

    /// Levels of the first partials in dB
    pub fn levels(&self, place: Place, dynamic: Dynamic, out: &mut [f32; PARTIALS]) {
        Self::blend(&self.levels, PARTIALS, place, dynamic, out);
    }

    /// Bow noise per band in dB
    pub fn noise(&self, place: Place, dynamic: Dynamic, out: &mut [f32; NOISE_BANDS]) {
        Self::blend(&self.noise, NOISE_BANDS, place, dynamic, out);
    }

    #[inline(always)]
    pub fn body_db(&self, BodyPlace(i, share): BodyPlace) -> f32 {
        self.body_db[i] + (self.body_db[i + 1] - self.body_db[i]) * share
    }

    #[inline(always)]
    pub fn body_phase(&self, BodyPlace(i, share): BodyPlace) -> f32 {
        self.body_phase[i] + (self.body_phase[i + 1] - self.body_phase[i]) * share
    }
}

pub struct Tables {
    pub cello: Instrument,
    pub viola: Instrument,
    pub violin: Instrument,
    attack: Vec<f32>,
    pub noise_edges: Vec<f32>,
    pub noise_sustain: Vec<f32>,
    pub noise_attack: Vec<f32>,
}

struct Reader(usize);

impl Reader {
    fn take(&mut self, count: usize, divisor: f32) -> Vec<f32> {
        let from = self.0;
        self.0 += 2 * count;
        PACKED[from..self.0].as_chunks::<2>().0.iter().map(|&b| f32::from(i16::from_le_bytes(b)) / divisor).collect()
    }

    fn instrument(&mut self) -> Instrument {
        Instrument {
            low_note: self.take(1, 1.0)[0],
            body_db: self.take(BODY_POINTS, 100.0),
            body_phase: self.take(BODY_POINTS, 100.0),
            levels: self.take(DYNAMICS * NOTES * PARTIALS, 10.0),
            noise: self.take(DYNAMICS * NOTES * NOISE_BANDS, 10.0),
        }
    }
}

impl Tables {
    pub fn unpack() -> Tables {
        let mut reader = Reader(0);
        let tables = Tables {
            cello: reader.instrument(),
            viola: reader.instrument(),
            violin: reader.instrument(),
            attack: reader.take(DYNAMICS * ENVELOPES * ENVELOPE_STEPS, 1000.0),
            noise_edges: reader.take(NOISE_BANDS + 1, 1.0),
            noise_sustain: reader.take(DYNAMICS * NOISE_BANDS, 10.0),
            noise_attack: reader.take(DYNAMICS * NOISE_BANDS, 10.0),
        };
        assert_eq!(reader.0, PACKED.len());
        tables
    }

    /// How far a partial has risen `seconds` into the measured attack; past its end it settles at the held level
    #[inline(always)]
    pub fn attack(&self, dynamic: usize, partial: usize, place: AttackPlace) -> f32 {
        let from = (dynamic * ENVELOPES + partial.min(ENVELOPES - 1)) * ENVELOPE_STEPS;
        let curve = &self.attack[from..from + ENVELOPE_STEPS];
        let level = curve[place.step] + (curve[place.step + 1] - curve[place.step]) * place.share;
        level + (1.0 - level) * place.settled
    }

    /// Time at which the fundamental reaches half its level
    pub fn half_time(&self, dynamic: usize) -> f32 {
        let from = dynamic * ENVELOPES * ENVELOPE_STEPS;
        let curve = &self.attack[from..from + ENVELOPE_STEPS];
        let step = curve.iter().position(|&level| level >= 0.5).unwrap_or(ENVELOPE_STEPS - 1);
        (step as f32 + 0.5) * ENVELOPE_STEP
    }
}

/// A moment in the attack curves
#[derive(Clone, Copy)]
pub struct AttackPlace {
    step: usize,
    share: f32,
    settled: f32,
}

impl AttackPlace {
    pub fn of(seconds: f32) -> AttackPlace {
        let x = seconds / ENVELOPE_STEP;
        let end = (ENVELOPE_STEPS - 1) as f32;
        if x < end {
            return AttackPlace { step: x as usize, share: x - x.floor(), settled: 0.0 };
        }
        let settled = 1.0 - (-(x - end) / (0.5 * ENVELOPE_STEPS as f32)).exp();
        AttackPlace { step: ENVELOPE_STEPS - 2, share: 1.0, settled }
    }
}
