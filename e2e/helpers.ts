// Shared steps of the end-to-end tests: open the app (with a hash), get past the welcome page, aim at the canvas.
import { expect, type Page } from '@playwright/test';
import type {} from '../src/ui/test-hook'; // window.__wumble

export const collectErrors = (page: Page): string[] => {
  const errors: string[] = [];
  page.on('console', (message) => {
    if (message.type() === 'error') errors.push(message.text());
  });
  page.on('pageerror', (error) => errors.push(error.message));
  return errors;
};

export interface OpenOptions {
  readonly keepWelcome?: boolean; // the welcome page stays open, so a test can look at it
  readonly query?: string; // e.g. the relay of the audience tests
  readonly quiet?: boolean; // band and radio off: for the long tests, which are about something else
}

// The band and the radio play from the first click. A test that is not about them asks for quiet, because a runner
// that renders drums, bass, chords and phrases while it is asked to click has no hands free.
const hushed = (hash: string): string => (hash === '' ? '#band=0&radio=0' : `${hash}&band=0&radio=0`);

// Opens the app and presses Play, which is what starts the sound – unless `keepWelcome`
export const openApp = async (
  page: Page,
  hash = '',
  { keepWelcome = false, query = '', quiet = false }: OpenOptions = {},
): Promise<void> => {
  await page.goto(`./${query}${quiet ? hushed(hash) : hash}`);
  await expect(page.locator('wm-header h1')).not.toBeEmpty();
  await page.waitForFunction(() => '__wumble' in window);
  if (keepWelcome) return;
  const play = page.locator('wm-welcome button');
  if (await play.isVisible()) await play.click();
};

// The relay of relay-setup.ts, as the app's `?relay=` override
export const relayQuery = (): string => `?relay=ws://127.0.0.1:${process.env.KF_RELAY_PORT ?? ''}/ws`;

export interface PagePoint {
  readonly x: number;
  readonly y: number;
}

const ARRIVED_PX = 1; // well inside every stripe the tests aim at

// Where to click on the canvas: `tone:<index>` for a stripe, `chord:<index>` for a chord of the map.
// Stripes glide to a new width when a song, a style or a chord changes, some by several times their own width. A
// point taken on the way lies on the neighbour by the time the click arrives, so this waits until the stripe is
// there. The chords of the map only grow and shrink; their centres stay.
export const stripePoint = async (page: Page, target: string): Promise<PagePoint> => {
  const look = (): Promise<{ point: PagePoint; away: number } | null> =>
    page.evaluate((what) => {
      const [kind, value] = what.split(':');
      const index = Number(value);
      const hook = window.__wumble;
      const now = kind === 'chord' ? hook.spotCentre(index) : hook.stripeCentre(index);
      const rest = kind === 'chord' ? now : hook.restingCentre(index);
      const box = document.querySelector('wm-field canvas')?.getBoundingClientRect();
      if (now === null || rest === null || box === undefined) return null;
      return {
        point: { x: box.x + rest.x, y: box.y + rest.y },
        away: Math.hypot(now.x - rest.x, now.y - rest.y),
      };
    }, target);
  let point: PagePoint = { x: 0, y: 0 };
  // Asked from out here rather than awaited in the page: one wait for a frame in there never returned in WebKit.
  // No limit of its own – how long a glide takes is the machine's business, and the test has a limit already.
  await expect
    .poll(
      async () => {
        const seen = await look();
        if (seen === null) throw new Error(`${target} is not on the field`);
        point = seen.point;
        return seen.away;
      },
      { message: `${target} comes to rest`, intervals: [20], timeout: 0 },
    )
    .toBeLessThanOrEqual(ARRIVED_PX);
  return point;
};

// Where to click for a MIDI note, wherever the field happens to put it
export const tonePoint = async (page: Page, midi: number): Promise<PagePoint> => {
  const tone = await page.evaluate((m) => window.__wumble.app.store.model().tones.indexOf(m), midi);
  if (tone < 0) throw new Error(`${String(midi)} is not on the field`);
  return stripePoint(page, `tone:${String(tone)}`);
};

// Two frames: the field draws on the next animation frame after a change
export const nextFrames = (page: Page, frames = 2): Promise<void> =>
  page.evaluate(
    (n) =>
      new Promise<void>((resolve) => {
        const step = (left: number): void => {
          if (left === 0) {
            resolve();
            return;
          }
          requestAnimationFrame(() => {
            step(left - 1);
          });
        };
        step(n);
      }),
    frames,
  );
