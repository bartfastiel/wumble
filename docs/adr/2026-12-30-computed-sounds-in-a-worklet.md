# Cello and Drift are computed on the audio thread

Date: 2026-12-30 · Status: proposed

## Context

Two sounds were asked for that Wumble could not make: a cello that is alive while it is held, and a wide pad whose
layers drift against each other. A looped recording repeats itself, and the oscillator nodes of the browser offer
neither measured partials nor bow noise.

## Decision

A small Rust engine (`timbre/`), compiled to WebAssembly, runs in one AudioWorklet. It is fetched when one of its sounds
is chosen; until it is ready – or where it cannot run – the e-piano bridges, at its own levels.

- **Exact pitch.** The engine takes hertz per tone. The cello is centred on it; its only motion is a sine vibrato of at
  most ±15 cents. The pad's ensemble drifts around the tone, never away from it.
- **The chord comes from the map.** The pad spreads the chosen chord over its layers, each in its own octave.
- **Shaping reaches the instrument.** Dragging up is more bow, not an opened filter.

- **Published under MIT.** The author of both instruments places their source and the measured tables under the license
  of this repository.

- **The pad accompanies, a bowed string sings above it.** A melody on the pad itself drowns in it. Both hands are mixed so
  that the melody stands about 9 dB above the chord.
- **The pad yields to a held tone.** Two copies of one tone, one steady and one drifting, beat against each other and the
  held tone flickers. The pad takes back the tones the melody holds; the rest of the chord keeps drifting.

## Consequences

Building needs the Rust toolchain. The engine adds about 90 kB (gzip), but only for those who choose these sounds.

## Rejected

_Recording both sounds into samples._ No toolchain and no computing, but the loop would be heard in exactly the long
tones these sounds are for, and a held tone could only be filtered, not bowed.

_Committing the compiled module._ Nobody could tell whether it matches its source.

_Chords chosen by the pad itself._ One key that brings a whole chord takes the harmony away from the left hand.
