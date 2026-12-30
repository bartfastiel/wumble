// What the page tells the audio thread. The order of the parts is the engine's own (timbre/src/lib.rs).
export const TIMBRE_PARTS = ['solo', 'section', 'padLead', 'padChord', 'padBass'] as const;
export type TimbrePart = (typeof TIMBRE_PARTS)[number];

export const PROCESSOR = 'wumble-timbre';

export interface ToneOn {
  readonly type: 'on';
  readonly at: number; // seconds of the audio clock
  readonly id: number;
  readonly part: number; // index into TIMBRE_PARTS
  readonly hz: number;
  readonly gain: number;
  readonly tone: number; // position in the chord: root, third, fifth, seventh
}
export interface ToneOff {
  readonly type: 'off';
  readonly at: number;
  readonly id: number;
}
export interface ToneShape {
  readonly type: 'shape';
  readonly at: number;
  readonly id: number;
  readonly brightness: number;
  readonly vibrato: number;
}
export type TimbreEvent = ToneOn | ToneOff | ToneShape;

export interface TimbreProcessorOptions {
  readonly module: WebAssembly.Module;
}
