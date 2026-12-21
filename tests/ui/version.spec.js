import { readFileSync } from 'node:fs';
import { test as browserTest } from '@playwright/test';
import { test, expect, start, calls } from './helpers.js';

test('the rail waits for the installed version even when bootstrap is slow', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = f => f.hold('get_bootstrap'); });
  await page.goto('/tests/ui/launcher.html');
  await expect(page.getByText('Загрузка HostDeck Launcher...')).toBeVisible();
  await expect.poll(async () => (await calls(page, 'get_bootstrap')).length).toBe(1);
  const version = page.locator('.rail-ver');
  await expect(version).toBeHidden();
  await page.evaluate(() => {
    const { boot, pending } = window.fixture;
    pending.get_bootstrap[0].resolve({ ...boot, appVersion: '9.8.7-test' });
  });
  await expect(version).toHaveText('v9.8.7-test');
});

test('bootstrap without a version does not display a fallback number or a bare v', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = f => { delete f.boot.appVersion; }; });
  await start(page);
  await expect(page.locator('.rail-ver')).toBeHidden();
});

browserTest('the browser preview displays the package version', async ({ page }) => {
  const { version } = JSON.parse(readFileSync(new URL('../../package.json', import.meta.url), 'utf8'));
  await page.goto('/');
  await expect(page.locator('.rail-ver')).toHaveText(`v${version}`);
});

test('at 100% the version rail fits across width breakpoints and can still scroll vertically', async ({ page }) => {
  await start(page);
  await page.evaluate(() => document.fonts.ready);
  const rail = page.locator('.rail');
  for (const [width, height] of [[1380, 860], [1200, 720], [960, 640], [640, 310]]) {
    await page.setViewportSize({ width, height });
    const sizes = await rail.evaluate(el => ({ width: el.clientWidth, scrollWidth: el.scrollWidth,
      height: el.clientHeight, scrollHeight: el.scrollHeight }));
    expect(sizes.scrollWidth, `rail at ${width}px`).toBe(sizes.width);
    if (height === 310) {
      expect(sizes.scrollHeight).toBeGreaterThan(sizes.height);
      await rail.locator('.rail-ver').scrollIntoViewIfNeeded();
    } else {
      const label = rail.getByText('Настройки', { exact: true });
      expect(await label.evaluate(el => el.clientHeight)).toBe(await label.evaluate(el => parseFloat(getComputedStyle(el).lineHeight)));
    }
    await expect(rail.locator('.rail-ver')).toBeInViewport({ ratio: 1 });
  }
});

test('profile action hints are readable without a separate accent edge', async ({ page }) => {
  await start(page);
  await page.getByRole('button', { name: 'Дополнительные действия' }).focus();
  const tip = page.getByRole('tooltip');
  await expect(tip).toContainText('Клонировать');
  const borders = await tip.evaluate(el => {
    const { borderLeft, borderRight } = getComputedStyle(el);
    return { left: borderLeft, right: borderRight };
  });
  expect(borders.left).toBe(borders.right);
});


browserTest('application version is consistent across package, Tauri and Cargo manifests', () => {
  const read = file => readFileSync(new URL(`../../${file}`, import.meta.url), 'utf8');
  const version = JSON.parse(read('package.json')).version;
  const lock = JSON.parse(read('package-lock.json'));
  expect(lock.version).toBe(version);
  expect(lock.packages[''].version).toBe(version);
  expect(JSON.parse(read('src-tauri/tauri.conf.json')).version).toBe(version);
  expect(read('src-tauri/Cargo.toml')).toMatch(new RegExp(`\\[package\\][\\s\\S]*?version = "${version.replaceAll('.', '\\.') }"`));
  expect(read('src-tauri/Cargo.lock').replaceAll('\r\n', '\n')).toContain(`name = "hostdeck-launcher"\nversion = "${version}"`);
});
