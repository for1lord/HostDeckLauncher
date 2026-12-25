import { test as browserTest } from '@playwright/test';
import { test, expect, button, nav, start, calls } from './helpers.js';

const slider = (page) => page.getByRole('slider', { name: 'Масштаб интерфейса' });
const reset = (page) => button(page, 'Сбросить масштаб до 100%');
const viewport = (scale) => ({ width: Math.round(960 * 100 / scale), height: Math.round(640 * 100 / scale) });

// WebView zoom changes the *logical* viewport of a fixed-size desktop window.
// Exercise scale changes in a fixed-size window around the responsive breakpoint.
test('dragging the scale in a resized window previews the number, not the page layout', async ({ page }) => {
  await page.exposeFunction('resizeForZoom', scale => page.setViewportSize(viewport(scale)));
  await page.addInitScript(() => { window.configureFixture = f => {
    f.boot.settings.uiScale = 95;
    f.handlers.preview_ui_scale = ({ scale }) => window.resizeForZoom(scale);
    const save = f.handlers.update_settings;
    f.handlers.update_settings = async args => {
      if (args.settings.uiScale !== f.boot.settings.uiScale) await window.resizeForZoom(args.settings.uiScale);
      return save(args);
    };
  }; });
  await start(page); await nav(page, 'Настройки');
  await page.setViewportSize(viewport(95));
  const range = slider(page);
  await expect(range).toHaveValue('95');
  await page.getByLabel(/API-ключ CurseForge/).fill('unsaved-draft');
  await range.scrollIntoViewIfNeeded();
  const box = await range.boundingBox();
  const at = value => box.x + 8.5 + (box.width - 17) * (value - 80) / 70; // native range with a 17px thumb
  const y = box.y + box.height / 2;
  await page.mouse.move(at(95), y); await page.mouse.down();
  await expect.poll(async () => (await calls(page, 'update_settings')).length).toBe(1); // key auto-saved on blur
  for (const pct of [100, 130, 80, 150]) {
    await page.mouse.move(at(pct), y, { steps: 3 });
    await expect(range).toHaveValue(String(pct));
    await expect(page.locator('.field').filter({ has: range }).locator('.val')).toHaveText(`${pct}%`);
    expect(await calls(page, 'preview_ui_scale')).toHaveLength(0);
    expect(await calls(page, 'update_settings')).toHaveLength(1);
    expect(await range.boundingBox()).toEqual(box);
  }
  await page.mouse.up();
  await expect.poll(() => page.viewportSize()).toEqual(viewport(150));
  await expect.poll(async () => (await calls(page, 'update_settings')).length).toBe(2);
  const writes = await calls(page, 'update_settings');
  expect(writes[1].settings).toMatchObject({ uiScale: 150, curseforgeApiKey: 'unsaved-draft' });
  await expect(page.getByLabel(/API-ключ CurseForge/)).toHaveValue('unsaved-draft');
  await expect(range).toBeInViewport({ ratio: 1 });
  await nav(page, 'Миры'); await nav(page, 'Настройки');
  await expect(range).toHaveValue('150');
  await reset(page).click();
  await expect.poll(() => page.viewportSize()).toEqual(viewport(100));
  expect((await calls(page, 'update_settings')).map(c => c.settings.uiScale)).toEqual([95, 150, 100]);
  expect(await calls(page, 'preview_ui_scale')).toHaveLength(0);
});

test('keyboard scale changes and reset stay ordered; a failed write restores the saved value', async ({ page }) => {
  await start(page); await nav(page, 'Настройки');
  await page.evaluate(() => window.fixture.hold('update_settings'));
  const range = slider(page);
  await range.press('ArrowLeft'); await expect(range).toHaveValue('95');
  await reset(page).click(); // return to 100 even though the 95% write has not completed
  await expect(range).toHaveValue('100');
  const writes = () => calls(page, 'update_settings').then(list => list.map(c => c.settings.uiScale));
  expect(await writes()).toEqual([95]);
  const finish = (n, fail = false) => page.evaluate(({ n, fail }) => {
    const f = window.fixture, req = f.pending.update_settings[n];
    if (fail) req.reject('read-only settings');
    else req.resolve(f.boot.settings = f.calls.filter(c => c.cmd === 'update_settings')[n].args.settings);
  }, { n, fail });
  await finish(0);
  await expect.poll(writes).toEqual([95, 100]);
  await finish(1); await expect(range).toHaveValue('100');
  await range.press('Home'); await expect(range).toHaveValue('80');
  await finish(2, true);
  await expect(page.locator('.toast.err')).toContainText('read-only settings');
  await expect(range).toHaveValue('100');
  await range.press('End');
  await finish(3);
  await expect(range).toHaveValue('150');
  await page.getByLabel(/API-ключ CurseForge/).fill('edited-key');
  await page.getByLabel(/API-ключ CurseForge/).press('Tab');
  await expect.poll(async () => (await calls(page, 'update_settings')).length).toBe(5);
  await finish(4);
  await expect.poll(writes).toEqual([95, 100, 80, 150, 150]);
  expect((await calls(page, 'update_settings'))[4].settings.curseforgeApiKey).toBe('edited-key');
  await nav(page, 'Миры'); await nav(page, 'Настройки');
  await expect(range).toHaveValue('150');
  await expect(page.getByLabel(/API-ключ CurseForge/)).toHaveValue('edited-key');
});

// Exercise the real CSS zoom fallback as well as the desktop IPC path above.
browserTest('browser preview zoom is applied only on release and reset', async ({ page }) => {
  await page.setViewportSize(viewport(100));
  await page.goto('/'); await nav(page, 'Настройки');
  const range = slider(page), root = page.locator('html');
  await range.scrollIntoViewIfNeeded();
  const box = await range.boundingBox(), y = box.y + box.height / 2;
  await page.mouse.move(box.x + 8.5 + (box.width - 17) * 20 / 70, y);
  await page.mouse.down(); await page.mouse.move(box.x + box.width - 1, y, { steps: 5 });
  await expect(range).toHaveValue('150');
  await expect(root).toHaveCSS('zoom', '1');
  await page.mouse.up();
  await expect(root).toHaveCSS('zoom', '1.5');
  await expect(range).toBeInViewport({ ratio: 1 });
  await reset(page).click();
  await expect(range).toHaveValue('100');
  await expect(root).toHaveCSS('zoom', '1');
});
