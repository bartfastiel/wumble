//! The computed sounds of Wumble, compiled to WebAssembly and run inside an AudioWorklet (`src/audio/timbre`).
//!
//! The worklet tells the engine which tones begin and end and calls `wumble_render` once per audio quantum. After
//! `wumble_init` nothing is allocated, so the memory never moves.

mod math;
pub mod pad;
pub mod strings;
mod tables;

use pad::{Pad, Part};
use strings::{Strings, Stroke};

pub const BLOCK: usize = 128;

/// Who asks for a tone – mirrored in `src/audio/timbre/messages.ts`
const SOLO: u32 = 0;
const SECTION: u32 = 1;
const PAD_LEAD: u32 = 2;
const PAD_CHORD: u32 = 3;
const PAD_BASS: u32 = 4;

const SOLO_DYNAMICS: f32 = 0.64;
const SECTION_DYNAMICS: f32 = 0.45; // an accompaniment is bowed more softly, not only turned down

pub struct Engine {
    strings: Strings,
    pad: Pad,
    /// strings, pad left, pad right
    pub out: [[f32; BLOCK]; 3],
}

impl Engine {
    pub fn new(rate: f32) -> Engine {
        Engine { strings: Strings::new(rate), pad: Pad::new(rate), out: [[0.0; BLOCK]; 3] }
    }

    /// One small step of the preparation; true once the engine can play
    pub fn prepare(&mut self) -> bool {
        self.strings.prepare() && self.pad.prepare()
    }

    pub fn note_on(&mut self, part: u32, id: u32, hz: f32, gain: f32, tone: u32) {
        if !(hz.is_finite() && gain.is_finite() && (8.0..=20_000.0).contains(&hz)) {
            return;
        }
        match part {
            SOLO => self.strings.note_on(Stroke { id, hz, gain, dynamics: SOLO_DYNAMICS }),
            SECTION => self.strings.note_on(Stroke { id, hz, gain, dynamics: SECTION_DYNAMICS }),
            PAD_LEAD => self.pad.note_on(id, Part::Lead, hz, gain),
            PAD_CHORD => self.pad.note_on(id, Part::Chord(tone), hz, gain),
            PAD_BASS => self.pad.note_on(id, Part::Bass, hz, gain),
            _ => {}
        }
    }

    pub fn note_off(&mut self, id: u32) {
        self.strings.note_off(id);
        self.pad.note_off(id);
    }

    pub fn shape(&mut self, id: u32, brightness: f32, vibrato: f32) {
        self.strings.shape(id, 0.2 + 0.8 * brightness, vibrato);
        self.pad.shape(id, brightness, vibrato);
    }

    /// One block; false when all of it is silence
    pub fn render(&mut self) -> bool {
        self.out = [[0.0; BLOCK]; 3];
        let [strings, left, right] = &mut self.out;
        let bowed = self.strings.render(strings);
        let drifting = self.pad.render(left, right);
        bowed || drifting
    }
}

#[cfg(target_arch = "wasm32")]
mod exports {
    use super::Engine;
    use std::cell::RefCell;

    thread_local! {
        static ENGINE: RefCell<Option<Box<Engine>>> = const { RefCell::new(None) };
    }

    fn with<T: Default>(action: impl FnOnce(&mut Engine) -> T) -> T {
        ENGINE.with_borrow_mut(|engine| engine.as_mut().map_or_else(T::default, |engine| action(engine)))
    }

    /// Creates the engine and returns the address of its output: three blocks of 128 samples
    #[no_mangle]
    pub extern "C" fn wumble_init(rate: f32) -> *const f32 {
        ENGINE.with_borrow_mut(|engine| engine.insert(Box::new(Engine::new(rate))).out.as_ptr().cast())
    }

    #[no_mangle]
    pub extern "C" fn wumble_prepare() -> bool {
        with(Engine::prepare)
    }

    #[no_mangle]
    pub extern "C" fn wumble_note_on(part: u32, id: u32, hz: f32, gain: f32, tone: u32) {
        with(|engine| engine.note_on(part, id, hz, gain, tone));
    }

    #[no_mangle]
    pub extern "C" fn wumble_note_off(id: u32) {
        with(|engine| engine.note_off(id));
    }

    #[no_mangle]
    pub extern "C" fn wumble_shape(id: u32, brightness: f32, vibrato: f32) {
        with(|engine| engine.shape(id, brightness, vibrato));
    }

    #[no_mangle]
    pub extern "C" fn wumble_render() -> bool {
        with(Engine::render)
    }
}
