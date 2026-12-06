import { test, expect, button, start } from './helpers.js';

for (const [width, height] of [[50, 400], [400, 50]]) {
  test(`profile icon stays inside its frame for a ${width}x${height} image`, async ({ page }) => {
    await page.addInitScript(({ width, height }) => {
      window.configureFixture = ({ boot }) => {
        const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}"><rect width="100%" height="100%" fill="red"/></svg>`;
        boot.instances[0].icon = `data:image/svg+xml,${encodeURIComponent(svg)}`;
      };
    }, { width, height });
    await start(page);
    for (const tab of ['Обзор', 'Настройки профиля']) {
      await button(page, tab).click();
      const frame = page.locator('.stage-emblem').filter({ has: page.locator('img') });
      const img = frame.locator('img');
      await expect(img).toBeVisible();
      const bounds = await frame.evaluate(el => {
        const frame = el.getBoundingClientRect(), image = el.querySelector('img').getBoundingClientRect();
        const style = getComputedStyle(el);
        return { frame: { left: frame.left, right: frame.right, top: frame.top, bottom: frame.bottom },
          image: { left: image.left, right: image.right, top: image.top, bottom: image.bottom },
          overflow: style.overflow, radius: style.borderRadius };
      });
      expect(bounds.image.left).toBeGreaterThanOrEqual(bounds.frame.left);
      expect(bounds.image.right).toBeLessThanOrEqual(bounds.frame.right);
      expect(bounds.image.top).toBeGreaterThanOrEqual(bounds.frame.top);
      expect(bounds.image.bottom).toBeLessThanOrEqual(bounds.frame.bottom);
      expect(bounds.overflow).toBe('hidden');
      expect(bounds.radius).not.toBe('0px');
      if (tab === 'Настройки профиля') {
        const ram = await page.locator('#instRam').boundingBox();
        expect(ram.y).toBeGreaterThan(bounds.frame.bottom);
      }
    }
  });
}
