// Starts the timbre engine the first time a sound needs it and plays tones on it. Until it is ready – and where it
// cannot run at all – `play` declines, and the caller bridges with another sound.
import { bytesOf } from '../bytes';
import type { VoiceHandle } from '../engine';
import type { TimbreSound } from '../sounds';
import { PROCESSOR, TIMBRE_PARTS, type TimbreEvent, type TimbreProcessorOptions } from './messages';
import workletUrl from './worklet.ts?worker&url';

export const TIMBRE_WASM = 'timbre/timbre.wasm';

// The single-file build inlines both files as data URLs
interface InlinedTimbreHost {
  readonly __WUMBLE_TIMBRE__?: { readonly wasm: string; readonly worklet: string };
}

export interface TimbreOutputs {
  readonly strings: AudioNode;
  readonly pad: AudioNode;
}

export interface TimbreStore {
  load(): Promise<void>;
  play(sound: TimbreSound, freqs: readonly number[], at: number, gain: number): VoiceHandle | null;
}

export const createTimbreStore = (context: BaseAudioContext, outputs: () => TimbreOutputs): TimbreStore => {
  let loading: Promise<void> | null = null;
  let playing: AudioWorkletNode | null = null; // set once the engine can play
  let lastId = 0;

  const start = async (): Promise<void> => {
    const inlined = (globalThis as InlinedTimbreHost).__WUMBLE_TIMBRE__;
    const [module] = await Promise.all([
      bytesOf(inlined?.wasm ?? TIMBRE_WASM).then((bytes) => WebAssembly.compile(bytes)),
      context.audioWorklet.addModule(inlined?.worklet ?? workletUrl),
    ]);
    const processorOptions: TimbreProcessorOptions = { module };
    const node = new AudioWorkletNode(context, PROCESSOR, {
      numberOfInputs: 0,
      numberOfOutputs: 2,
      outputChannelCount: [1, 2],
      processorOptions,
    });
    const { strings, pad } = outputs();
    node.connect(strings, 0);
    node.connect(pad, 1);
    await new Promise<void>((resolve, reject) => {
      node.port.onmessage = () => {
        playing = node;
        resolve();
      };
      node.onprocessorerror = () => {
        playing = null;
        reject(new Error('the timbre engine stopped'));
      };
    });
  };

  return {
    load: () => {
      loading ??= start().catch((error: unknown) => {
        console.warn('timbre', error);
      });
      return loading;
    },
    play: (sound, freqs, at, gain) => {
      const node = playing;
      if (node === null) return null;
      const send = (event: TimbreEvent): void => {
        node.port.postMessage(event);
      };
      const part = TIMBRE_PARTS.indexOf(sound.part);
      const ids = freqs.map((hz, tone) => {
        const id = ++lastId;
        send({ type: 'on', at, id, part, hz, gain, tone });
        return id;
      });
      return {
        shape: (brightness, vibrato) => {
          for (const id of ids) send({ type: 'shape', at: context.currentTime, id, brightness, vibrato });
        },
        release: (releaseAt) => {
          for (const id of ids) send({ type: 'off', at: releaseAt, id });
        },
      };
    },
  };
};
