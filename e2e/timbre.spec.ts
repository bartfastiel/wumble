import { expect, test } from './fixtures';
import { collectErrors, openApp, stripePoint } from './helpers';

test.describe('computed sounds', () => {
  for (const [name, combi] of [
    ['Cello', 'cello'],
    ['Drift', 'drift'],
  ] as const) {
    test(`${name} can be chosen, gets ready and plays`, async ({ page }) => {
      const errors = collectErrors(page);
      const warnings: string[] = [];
      page.on('console', (message) => {
        if (message.type() === 'warning') warnings.push(message.text());
      });
      await openApp(page, '', { quiet: true });
      await page.locator('wm-header button[data-section=sound]').click();
      await page.locator(`.pop .tile[title^="${name}"]`).click();
      await page.keyboard.press('Escape');
      expect(await page.evaluate(() => window.__wumble.app.store.get().combi)).toBe(combi);
      // resolves once the audio thread reports that the engine can play
      await page.evaluate((id) => window.__wumble.app.engine.setCombi(id), combi);
      const { x, y } = await stripePoint(page, 'tone:28');
      await page.mouse.move(x, y);
      await page.mouse.down();
      await page.mouse.move(x, y - 40, { steps: 4 });
      await page.mouse.up();
      expect(warnings.filter((text) => text.includes('timbre'))).toEqual([]);
      expect(errors).toEqual([]);
    });
  }
});
