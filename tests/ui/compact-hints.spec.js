import { test, expect, start, nav, button } from './helpers.js';

test('settings descriptions are tooltips rather than always-visible subtitles', async ({ page }) => {
  await start(page);
  await nav(page, 'Настройки');
  const settings = page.locator('.settings-view');
  for (const label of ['Показывать подсказки при наведении', 'Восстанавливать недостающие моды сборки', 'Автообновление модов перед запуском', 'Сворачивать в трей при закрытии окна', 'Убирать в трей при сворачивании окна', 'Скрывать лаунчер при запуске Minecraft']) {
    const row = settings.locator('.switch-row').filter({ hasText: label });
    await expect(row).toHaveCount(1);
    await expect(row).toHaveAttribute('data-tip', /.+/);
    await expect(row.locator('.sw-hint')).toHaveCount(0);
  }
});

test('server property descriptions stay in hover hints', async ({ page }) => {
  await start(page); await nav(page, /^Серверы/); await button(page, 'Настройки (properties)').click();
  const items = page.locator('.prop-item');
  expect(await items.count()).toBeGreaterThan(0);
  await expect(items.first()).toHaveAttribute('data-tip', /.+/);
  await expect(page.locator('.prop-hint')).toHaveCount(0);
});
