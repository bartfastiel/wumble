# Requirements

Status: draft · 2026-10-04

This document starts the second generation of Wumble. The first generation was a prototype: it proved the idea and
grew feature by feature. The second is a product. Every existing decision in `docs/adr/` may be questioned; the ones
that survive will be confirmed in the design, the rest superseded.

## 1. Vision

An instrument anyone can pick up and immediately sound good on, alone or with the people around them – built and
finished like a professional app: fast, consistent, and with nothing on the screen that has not been thought through
to the end.

Wumble is an instrument, not a learning app. It may make harmony visible, because that is what lets a hand find the
right note; it does not teach, test or score.

## 2. Principles

1. **Finished over complete.** A feature is either designed through to the last detail or left out. Fewer features,
   each one polished, beats many half-done ones.
2. **One piece, everywhere.** The playing surface for the melody, the one for the accompaniment, and every setting
   share one visual and interaction language – the same materials, the same shapes, the same behaviour. There is no
   "dynamic instrument below, conventional menu above", and no difference in look between the left and the right.
3. **Latency is the medium.** Sound and picture follow the finger without perceptible delay; nothing – not graphics,
   not the network, not garbage collection – may ever touch the audio.
4. **Automate the accompaniment, never the player.** The app may play the band and follow the harmony; the melody
   belongs to the hand.
5. **Clean rights.** Every sound, sample, song, model and its training data has a licence that allows redistribution
   in a public, MIT-licensed project, and is credited.

## 3. Situations

| #   | Situation                                                                                    | What matters                                                  |
| --- | -------------------------------------------------------------------------------------------- | ------------------------------------------------------------- |
| S1  | **Playing alone** – one person, a tablet or phone, wants to express something and sound good | sound quality, expressive control, accompaniment that follows |
| S2  | **Family / party** – a table, children, guests with their own phones, singing together       | zero setup, joining by QR code, songs with lyrics             |

Not a target: teaching (scores, points, lessons), stage performance with professional gear.

## 4. Platforms

In order of priority: browser (desktop), Android phone, iPad, Windows, Linux, iPhone, Android tablet. Delivered as a
web app (installable as a PWA); store packaging is out of scope for this generation.

Usable at once, everywhere: no extra hardware, no installation required, no account.

## 5. Scope

**Must**

- Playing surface for melody and harmony, multi-touch, two hands (to be designed anew – see `design.md`)
- **Left side – accompaniment.** Choosing the harmony, and right there with it: whether the accompaniment runs
  automatically, which schema it follows (twelve-bar blues, pop progressions, …), and muting or switching it off.
- **Right side – melody.** Playing the tones, and right there with it: choosing the instrument they sound on.
- Settings live with the hand they affect; there is no separate settings page.
- **A note is shaped for as long as it sounds.** How a key is struck sets how a note begins; what the finger does
  while holding it keeps changing the note – louder and softer within one stroke, as a violinist does with the bow,
  or starting plain and growing into vibrato, as a singer does. Loudness changes the timbre, not only the level.
  (Signals and gestures to be determined in `analysis.md`.)
- Automatic accompaniment: band with grooves and chord schemas, and harmony that follows the melody
- Sounds from electronic (house, disco, synth-pop in the spirit of the 1970s/80s) to classical (strings, brass,
  woodwinds, orchestra), hybrid: synthesis plus samples where synthesis does not convince
- A grand piano of the highest quality the platform allows – sample playback is a first-class part of the engine
- Songs with full lyrics, karaoke on the guests' devices
- Guests join by QR code: sing along or play along on their own device
- Keys and styles (scales with their own chord sets)
- One look: white lacquer like the keys of a grand piano, elegant and restrained, used for everything on screen

**Could** (only if they fit the design without compromise)

- Looper
- Sound models learned from samples (investigated separately; adopted only if they match the samples they replace)
- Microphone input (vocoder)
- Alternative tunings (just intonation, historical temperaments)

**Out** for this generation

- Radio mode (the app playing melodies on its own)
- The app playing a song's melody for the singers
- Learning mode, scoring, the rope through the song
- Sheet-music scanning
- Several looks
- Native store apps
- MIDI in and out – the instrument needs nothing but the device it runs on

## 6. Quality goals

Targets are measured on the reference devices, in a release build. Numbers marked _(assumed)_ are proposals to confirm.

| Goal            | Target                                                                                                                                                                        |
| --------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Touch to sound  | input reaches the audio thread within one render quantum (≈ 3 ms at 48 kHz) of the event; total latency no more than the device's reported output latency + 10 ms _(assumed)_ |
| Audio stability | no dropout in a 30-minute session with full band and 10 voices on the low reference device _(assumed)_                                                                        |
| Frame rate      | steady at the display rate (60 Hz, 120 Hz where offered) on the reference devices; degrades in resolution, never in rate                                                      |
| Start           | first sound within 2 s on a 4G connection; large sample sets load later, in the background _(assumed)_                                                                        |
| Robustness      | recovers from a lost graphics context, an interrupted audio session (phone call, app switch) and a dropped network connection without a reload                                |
| Usability       | a first-time user produces music within 10 seconds and finds every setting without help                                                                                       |
| Accessibility   | every control has an accessible name, works at 200 % text size, and does not rely on colour alone                                                                             |
| Code quality    | as before: TypeScript strict, tests, coverage ≥ 90 % on non-UI code, quality gate green, `main` only moves forward                                                            |

Reference device: **Google Pixel 6 Pro** (Android 17, Chrome). Every target above must hold there; other devices are
checked against it, not instead of it.

## 7. Constraints

- Hosting stays on the existing server; a sub-domain of `wer-ist-daniel-schwarz.de`. The server must send the headers
  for cross-origin isolation (needed for shared memory between the audio thread and the page).
- Public repository, MIT licence; everything in the repository English, user text via i18n.
- No resemblance to existing patented playing surfaces: no grid with a chord per row, and no single press that sounds
  chord and melody at the same time.
- Songs: public domain only, verified against a score.

## 8. Open questions

1. How large may the piano download be, and may it load after the first sound?
2. May the app use the microphone (vocoder, later singing as input)?
3. Do learned sound models have to run on every device, or may they fall back to plain synthesis on weaker ones?
4. Do alternative tunings stay at all?
