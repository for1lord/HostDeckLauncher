import { test, expect, start, nav, button } from './helpers.js';

test('turning off hints suppresses native and custom tooltips, including newly rendered views', async ({ page }) => {
  await start(page);
  const servers = button(page.locator('.rail'), 'Серверы');
  await servers.hover();
  await expect(page.getByRole('tooltip')).toContainText('Встроенные серверы');
  await nav(page, 'Настройки');
  await page.getByRole('switch', { name: 'Показывать подсказки при наведении' }).click();
  await servers.hover();
  await expect(page.getByRole('tooltip')).toHaveCount(0);
  await expect(servers).not.toHaveAttribute('title');
  await nav(page, /^Серверы/);
  await expect(page.locator('.side-item').first()).not.toHaveAttribute('title');
  await expect(page.locator('body [title]')).toHaveCount(0);
  await nav(page, 'Настройки');
  await page.getByRole('switch', { name: 'Показывать подсказки при наведении' }).click();
  await servers.hover();
  await expect(page.getByRole('tooltip')).toContainText('Встроенные серверы');
  await expect(servers).not.toHaveAttribute('title');
});
