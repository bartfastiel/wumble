// The audio thread: runs the timbre engine (timbre/, Rust compiled to WebAssembly) once per render quantum. Output 0
// carries the bowed strings, output 1 the pad in stereo, so that each gets its own share of reverb.
import { PROCESSOR, type TimbreEvent, type TimbreProcessorOptions } from './messages';
import { Schedule } from './schedule';

// The AudioWorkletGlobalScope is not part of TypeScript's DOM library
declare abstract class AudioWorkletProcessor {
  readonly port: MessagePort;
  abstract process(inputs: Float32Array[][], outputs: Float32Array[][]): boolean;
}
declare function registerProcessor(
  name: string,
  processor: new (options: { readonly processorOptions: TimbreProcessorOptions }) => AudioWorkletProcessor,
): void;
declare const sampleRate: number;
declare const currentTime: number;

interface TimbreExports {
  readonly memory: WebAssembly.Memory;
  wumble_init(rate: number): number;
  wumble_prepare(): number;
  wumble_note_on(part: number, id: number, hz: number, gain: number, tone: number): void;
  wumble_note_off(id: number): void;
  wumble_shape(id: number, brightness: number, vibrato: number): void;
  wumble_render(): number;
}

const QUANTUM = 128;
const STEPS = 6; // of the preparation per quantum: about a third of a second in all, a small part of each quantum

class TimbreProcessor extends AudioWorkletProcessor {
  private readonly engine: TimbreExports;
  private readonly blocks: readonly Float32Array[]; // strings, pad left, pad right
  private readonly schedule = new Schedule();
  private ready = false;

  constructor({ processorOptions }: { readonly processorOptions: TimbreProcessorOptions }) {
    super();
    this.engine = new WebAssembly.Instance(processorOptions.module, {}).exports as unknown as TimbreExports;
    const start = this.engine.wumble_init(sampleRate);
    // The engine allocates only in init, so the memory never grows and these views stay valid
    this.blocks = [0, 1, 2].map((i) => new Float32Array(this.engine.memory.buffer, start + i * QUANTUM * 4, QUANTUM));
    this.port.onmessage = ({ data }: MessageEvent<TimbreEvent>) => {
      this.schedule.add(data);
    };
  }

  process(_inputs: Float32Array[][], [strings, pad]: Float32Array[][]): boolean {
    // The tables are computed a little per quantum: all at once would tear a hole into whatever is playing
    if (!this.ready) {
      for (let i = 0; i < STEPS && !this.ready; i++) this.ready = this.engine.wumble_prepare() !== 0;
      if (this.ready) this.port.postMessage('ready');
      return true;
    }
    for (const event of this.schedule.due(currentTime + QUANTUM / sampleRate)) this.handle(event);
    if (this.engine.wumble_render() === 0) return true;
    [strings?.[0], pad?.[0], pad?.[1]].forEach((channel, i) => {
      const block = this.blocks[i];
      if (channel && block) channel.set(block);
    });
    return true;
  }

  private handle(event: TimbreEvent): void {
    if (event.type === 'on') this.engine.wumble_note_on(event.part, event.id, event.hz, event.gain, event.tone);
    else if (event.type === 'off') this.engine.wumble_note_off(event.id);
    else this.engine.wumble_shape(event.id, event.brightness, event.vibrato);
  }
}

registerProcessor(PROCESSOR, TimbreProcessor);
