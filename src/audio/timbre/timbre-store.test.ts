import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { FakeAudioContext, FakeGain, FakeNode } from '../__tests__/fake-audio-context';
import { createAudioEngine } from '../engine';
import { SOUNDS } from '../sounds';
import { createTimbreStore, TIMBRE_WASM } from './timbre-store';

const EMPTY_MODULE = new Uint8Array([0, 0x61, 0x73, 0x6d, 1, 0, 0, 0]);
let nodes: FakeWorkletNode[] = [];
class FakeWorkletNode extends FakeNode {
  readonly sent: unknown[] = [];
  onprocessorerror: (() => void) | null = null;
  readonly port: { onmessage: (() => void) | null; postMessage: (message: unknown) => void } = {
    onmessage: null,
    postMessage: (message) => this.sent.push(message),
  };
  constructor(
    context: FakeAudioContext,
    readonly name: string,
    readonly options: AudioWorkletNodeOptions,
  ) {
    super('worklet', context);
    nodes.push(this);
  }
}

const addModule = vi.fn(() => Promise.resolve());
const contextWithWorklet = (): FakeAudioContext =>
  Object.assign(new FakeAudioContext(), { audioWorklet: { addModule } });
const started = async (): Promise<FakeWorkletNode> => {
  await vi.waitFor(() => {
    expect(nodes[0]?.port.onmessage).toBeTypeOf('function');
  });
  const [node] = nodes;
  if (!node) throw new Error('no worklet node');
  return node;
};

beforeEach(() => {
  nodes = [];
  addModule.mockClear();
  vi.stubGlobal('AudioWorkletNode', FakeWorkletNode);
  vi.stubGlobal(
    'fetch',
    vi.fn(() => Promise.resolve(new Response(EMPTY_MODULE))),
  );
  vi.spyOn(console, 'warn').mockReturnValue(undefined);
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const setup = () => {
  const context = contextWithWorklet();
  const [strings, pad] = [context.createGain(), context.createGain()];
  const outputs = { strings: strings as unknown as AudioNode, pad: pad as unknown as AudioNode };
  return { context, strings, pad, store: createTimbreStore(context.asContext(), () => outputs) };
};

describe('createTimbreStore', () => {
  it('declines until the engine reports ready, then plays, shapes and releases every tone', async () => {
    const { context, strings, pad, store } = setup();
    expect(store.play(SOUNDS.cello, [220], 0, 1)).toBeNull();
    const loaded = store.load();
    expect(store.load()).toBe(loaded);
    const node = await started();
    expect(fetch).toHaveBeenCalledExactlyOnceWith(TIMBRE_WASM);
    expect(node.targets).toEqual([strings, pad]);
    expect(store.play(SOUNDS.cello, [220], 0, 1)).toBeNull();
    node.port.onmessage?.();
    await loaded;

    const voice = store.play(SOUNDS.driftPad, [220, 330], 1.5, 0.7);
    context.currentTime = 2;
    voice?.shape?.(0.6, 0.2);
    voice?.release(3);
    expect(node.sent).toEqual([
      { type: 'on', at: 1.5, id: 1, part: 2, hz: 220, gain: 0.7, tone: 0 },
      { type: 'on', at: 1.5, id: 2, part: 2, hz: 330, gain: 0.7, tone: 1 },
      { type: 'shape', at: 2, id: 1, brightness: 0.6, vibrato: 0.2 },
      { type: 'shape', at: 2, id: 2, brightness: 0.6, vibrato: 0.2 },
      { type: 'off', at: 3, id: 1 },
      { type: 'off', at: 3, id: 2 },
    ]);
  });

  it('declines again when the audio thread fails', async () => {
    const { store } = setup();
    const loaded = store.load();
    const node = await started();
    node.port.onmessage?.();
    await loaded;
    node.onprocessorerror?.();
    expect(store.play(SOUNDS.cello, [220], 0, 1)).toBeNull();
  });

  it('survives a browser without worklets', async () => {
    const store = createTimbreStore(new FakeAudioContext().asContext(), () => {
      throw new Error('never asked');
    });
    await store.load();
    expect(console.warn).toHaveBeenCalledOnce();
    expect(store.play(SOUNDS.cello, [220], 0, 1)).toBeNull();
  });

  it('takes the files of the single-file build from the page', async () => {
    vi.stubGlobal('__WUMBLE_TIMBRE__', {
      wasm: `data:application/wasm;base64,${btoa(String.fromCodePoint(...EMPTY_MODULE))}`,
      worklet: 'data:text/javascript;base64,',
    });
    const { store } = setup();
    void store.load();
    await started();
    expect(fetch).not.toHaveBeenCalled();
    expect(addModule).toHaveBeenCalledExactlyOnceWith('data:text/javascript;base64,');
  });
});

describe('the audio engine with a computed sound', () => {
  it('bridges with the e-piano until the sound is ready and lets everything go together', async () => {
    vi.stubGlobal(
      'Audio',
      class {
        setAttribute(): void {
          // the unlock element only needs to exist
        }
        play(): Promise<void> {
          return Promise.resolve();
        }
      },
    );
    const context = contextWithWorklet();
    const engine = createAudioEngine(context.asContext());
    void engine.setCombi('cello');
    engine.ensure();
    const before = context.nodes.length;
    engine.melody(440, 0).release(0);
    expect(context.nodes.slice(before).filter(({ kind }) => kind === 'oscillator')).toHaveLength(2);

    // the bridge brings its own level: a chord at the level of a computed sound would distort
    const bridged = context.nodes.length;
    engine.chord([220, 275, 330], 0.5).release(1);
    const amps = context.nodes.slice(bridged).filter((node) => node instanceof FakeGain);
    expect(amps.map(({ gain }) => gain.events[1]?.value)).toContain(SOUNDS.softPad.gain);

    const node = await started();
    node.port.onmessage?.();
    engine.melody(440, 1);
    engine.chord([220, 275], 1, 0.5).release(2);
    engine.releaseAll(4);
    expect(node.sent).toMatchObject([
      { type: 'on', part: 0, gain: SOUNDS.cello.gain },
      { type: 'on', part: 1, hz: 220, gain: SOUNDS.celli.gain / 2 },
      { type: 'on', part: 1, hz: 275 },
      { type: 'off', at: 2, id: 2 },
      { type: 'off', at: 2, id: 3 },
      { type: 'off', at: 4, id: 1 },
    ]);
  });
});
