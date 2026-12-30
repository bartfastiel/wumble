// The audio engine: three layers (melody, chord, bass) play the sounds of the current combi, drums for the band.
// Frequencies arrive in hertz; the theory decides the tuning (see the ADR on tuning).
import { type CombiId, LAYERS, type Layer, layerOf } from './combis';
import { createDrums, type DrumKind, type Drums } from './drums';
import { createMixer, type Mixer } from './effects';
import { createSampleStore, type SampleStore } from './sample-store';
import { playSamples } from './sampler';
import { type Sound, SOUNDS } from './sounds';
import { createSynths, type Stoppable, type Synths } from './synths';
import { createTimbreStore, type TimbreStore } from './timbre/timbre-store';
import { createUnlock } from './unlock';

export { COMBI_IDS } from './combis';
export type { CombiId } from './combis';
export type { DrumKind } from './drums';

export interface VoiceHandle {
  release(at: number): void;
  // Shaping a held note: brightness 0…1 opens it, vibrato 0…1 makes it waver
  shape?(brightness: number, vibrato: number): void;
}

export interface AudioEngine {
  ensure(): number; // create/resume on a user gesture, returns currentTime
  fadeIn(seconds: number): void; // from silence up to full, so nobody is startled by a loud speaker
  now(): number;
  melody(freq: number, at: number, gain?: number): VoiceHandle;
  chord(freqs: readonly number[], at: number, gain?: number): VoiceHandle;
  bass(freq: number, at: number, gain?: number): VoiceHandle;
  drum(kind: DrumKind, at: number, velocity?: number): void;
  setCombi(id: CombiId): Promise<void>; // loads samples lazily; synth fallback until decoded
  releaseAll(at?: number): void;
}

interface Wiring {
  readonly context: AudioContext;
  readonly mixer: Mixer;
  readonly synths: Synths;
  readonly drums: Drums;
  readonly store: SampleStore;
  readonly timbre: TimbreStore;
}

export function createAudioEngine(context?: AudioContext, sampleBase?: string): AudioEngine {
  let wiring: Wiring | null = null;
  let combi: CombiId = 'epiano';
  const voices = new Set<VoiceHandle>();
  const unlock = createUnlock();

  // Nothing exists before the first gesture: without one there is no running context anyway
  const wire = (): Wiring => {
    if (wiring) return wiring;
    const audioContext = context ?? new AudioContext({ latencyHint: 'interactive' });
    const mixer = createMixer(audioContext);
    wiring = {
      context: audioContext,
      mixer,
      synths: createSynths(audioContext),
      drums: createDrums(audioContext, mixer.compressor),
      store: createSampleStore(audioContext, sampleBase),
      timbre: createTimbreStore(audioContext, () => ({
        strings: mixer.output(SOUNDS.cello),
        pad: mixer.output(SOUNDS.driftPad),
      })),
    };
    return wiring;
  };

  // Sample sets and computed sounds of the combi; resolves once all of them can play
  const load = (id: CombiId): Promise<void> => {
    const { store, timbre } = wire();
    const loads = LAYERS.flatMap((layer) => {
      const { sound } = layerOf(id, layer);
      if (sound.type === 'timbre') return [timbre.load()];
      return sound.type === 'sample' ? [store.load(sound.set)] : [];
    });
    return Promise.all(loads).then(() => undefined);
  };

  // While a sample set is still loading, the e-piano bridges – no silent moment
  const sources = (sound: Sound, freqs: readonly number[], at: number, amp: GainNode, gain: number): Stoppable[] => {
    const { context: audioContext, synths, store } = wire();
    if (sound.type !== 'sample' && sound.type !== 'timbre') return synths.play(sound, freqs, at, amp, gain);
    const samples = sound.type === 'sample' ? store.samples(sound.set) : [];
    if (sound.type === 'timbre' || samples.length === 0) return synths.fm(SOUNDS.epiano, freqs, at, amp, gain);
    return playSamples(audioContext, samples, sound, freqs, at, amp, gain);
  };

  // A computed sound shapes and releases its tones itself; it only has to be remembered for releaseAll
  const computed = (sound: Sound, freqs: readonly number[], at: number, gain: number): VoiceHandle | null => {
    const tones = sound.type === 'timbre' ? wire().timbre.play(sound, freqs, at, gain) : null;
    if (tones === null) return null;
    const handle: VoiceHandle = {
      ...tones,
      release: (releaseAt) => {
        voices.delete(handle);
        tones.release(releaseAt);
      },
    };
    voices.add(handle);
    return handle;
  };

  // One voice: all frequencies of a sound through one amplifier into the sound's output. Release lets it decay, stops
  // the sources and detaches the amplifier once it is silent.
  const voice = (layer: Layer, freqs: readonly number[], at: number, scale: number): VoiceHandle => {
    const { context: audioContext, mixer } = wire();
    const wanted = layerOf(combi, layer);
    const ready = computed(wanted.sound, freqs, at, wanted.gain * scale);
    if (ready !== null) return ready;
    // Until then the whole e-piano combi stands in, at its own levels: at those of a computed sound it would distort
    const { sound, gain } = wanted.sound.type === 'timbre' ? layerOf('epiano', layer) : wanted;
    const amp = audioContext.createGain();
    const tone = audioContext.createBiquadFilter();
    const waver = audioContext.createGain();
    tone.type = 'lowpass';
    tone.frequency.value = 18000;
    tone.Q.value = 0.8;
    waver.gain.value = 1;
    amp.connect(tone);
    tone.connect(waver);
    waver.connect(mixer.output(sound));
    let lfo: OscillatorNode | null = null;
    let depth: GainNode | null = null;
    const stoppables = sources(sound, freqs, at, amp, gain * scale);
    const handle: VoiceHandle = {
      shape: (brightness, vibrato) => {
        const now = audioContext.currentTime;
        tone.frequency.setTargetAtTime(400 + brightness * brightness * 17000, now, 0.07);
        if (vibrato > 0.02 && lfo === null) {
          lfo = audioContext.createOscillator();
          depth = audioContext.createGain();
          lfo.frequency.value = 5;
          depth.gain.value = 0;
          lfo.connect(depth);
          depth.connect(waver.gain);
          lfo.start(now);
        }
        lfo?.frequency.setTargetAtTime(1.5 + vibrato * 5, now, 0.15);
        depth?.gain.setTargetAtTime(vibrato * 0.22, now, 0.15);
      },
      release: (releaseAt) => {
        voices.delete(handle);
        lfo?.stop(releaseAt + sound.release + 0.2);
        amp.gain.setTargetAtTime(0, releaseAt, sound.release / 4);
        const end = releaseAt + sound.release + 0.15;
        for (const source of stoppables) source.stop(end);
        setTimeout(
          () => {
            amp.disconnect();
            tone.disconnect();
            waver.disconnect();
          },
          (end - audioContext.currentTime) * 1000 + 100,
        );
      },
    };
    voices.add(handle);
    return handle;
  };

  const now = (): number => wiring?.context.currentTime ?? 0;

  return {
    ensure: () => {
      const { context: audioContext } = wire();
      if (audioContext.state !== 'running') void audioContext.resume();
      unlock();
      void load(combi);
      return audioContext.currentTime;
    },
    // Up from silence over `seconds`, so the first chord does not hit a speaker that is still turned up
    fadeIn: (seconds) => {
      const { context: audioContext, mixer } = wire();
      const at = audioContext.currentTime;
      mixer.master.gain.cancelScheduledValues(at);
      mixer.master.gain.setValueAtTime(0, at);
      mixer.master.gain.linearRampToValueAtTime(1, at + Math.max(0.01, seconds));
    },
    now,
    melody: (freq, at, gain = 1) => voice('melody', [freq], at, gain),
    chord: (freqs, at, gain = 1) => voice('chord', freqs, at, gain),
    bass: (freq, at, gain = 1) => voice('bass', [freq], at, gain),
    drum: (kind, at, velocity) => {
      wire().drums.hit(kind, at, velocity);
    },
    setCombi: (id) => {
      combi = id;
      return wiring ? load(id) : Promise.resolve();
    },
    releaseAll: (at = now()) => {
      // release() only ever deletes the handle it was just called with – safe during a Set for...of
      for (const handle of voices) handle.release(at);
    },
  };
}
