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
