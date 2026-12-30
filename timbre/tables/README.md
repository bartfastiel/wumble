# strings.bin

Measured tables of a cello, a viola and a violin, derived from single notes of the University of Iowa Musical Instrument
Samples (free to use without restriction). No recording is contained, only levels, phases and envelopes.

Little-endian `i16`, in this order; the divisor turns each value into its unit.

| Field                                            | Count        | Divisor |
| ------------------------------------------------ | ------------ | ------- |
| for cello, viola, violin:                        |              |         |
| – lowest measured note (MIDI)                    | 1            | 1       |
| – body resonance in dB, 48 per octave from 40 Hz | 402          | 100     |
| – body phase in radians, same grid               | 402          | 100     |
| – partial levels in dB [dynamic][note][partial]  | 3 × 46 × 64  | 10      |
| – bow noise in dB [dynamic][note][band]          | 3 × 46 × 25  | 10      |
| for the cello only:                              |              |         |
| – attack curves [dynamic][partial][4 ms step]    | 3 × 16 × 100 | 1000    |
| – noise band edges in Hz                         | 26           | 1       |
| – sustained noise in dB [dynamic][band]          | 3 × 25       | 10      |
| – noise during the attack in dB                  | 3 × 25       | 10      |
