import { test, expect, button, nav, start, calls } from './helpers.js';

const release = { version: 'v0.5.3', notes: '### Изменения\n- Исправлены иконки\n- Новые функции\n<img src="https://example.invalid/pixel" onerror="alert(1)">' };

test('a newer release appears at startup with safe notes and can be checked again', async ({ page }) => {
  await page.addInitScript(release => { window.configureFixture = ({ defaults }) => { defaults.check_launcher_release = release; }; }, release);
  await start(page);
  const dialog = page.getByRole('dialog', { name: 'Обновление лаунчера' });
  await expect(dialog).toBeVisible();
  await expect(dialog).toContainText('v0.5.3');
  await expect(dialog.locator('li')).toHaveCount(2);
  await expect(dialog.locator('img')).toHaveCount(0);
  await expect(button(dialog, 'Скачать обновление')).toBeVisible();
  await button(dialog, 'Позже').click();
  await nav(page, 'Настройки');
  await button(page, 'Проверить обновления').click();
  await expect(dialog).toBeVisible();
  expect(await calls(page, 'check_launcher_release')).toHaveLength(2);
});

test('up-to-date and failed manual checks are distinct and can be retried', async ({ page }) => {
  await start(page);
  await expect.poll(async () => (await calls(page, 'check_launcher_release')).length).toBe(1);
  await expect(page.getByRole('dialog', { name: 'Обновление лаунчера' })).toHaveCount(0);
  await nav(page, 'Настройки');
  await button(page, 'Проверить обновления').click();
  await expect(page.getByText('Установлена актуальная стабильная версия лаунчера')).toBeVisible();
  await page.evaluate(() => { window.fixture.handlers.check_launcher_release = () => { throw new Error('offline'); }; });
  await button(page, 'Проверить обновления').click();
  await expect(page.getByText(/Не удалось проверить обновления/)).toBeVisible();
  await page.evaluate(release => { window.fixture.handlers.check_launcher_release = () => release; }, release);
  await button(page, 'Проверить обновления').click();
  await expect(page.getByRole('dialog', { name: 'Обновление лаунчера' })).toBeVisible();
});

test('a startup network failure does not block the launcher', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = ({ handlers }) => {
    handlers.check_launcher_release = () => { throw new Error('offline'); };
  }; });
  await start(page);
  await expect.poll(async () => (await calls(page, 'check_launcher_release')).length).toBe(1);
  await expect(page.getByRole('dialog', { name: 'Обновление лаунчера' })).toHaveCount(0);
  await button(page, 'Настройки профиля').click();
  await expect(page.getByLabel('Название профиля')).toBeVisible();
});


test('checksum errors are shown without installing and a retry can succeed', async ({ page }) => {
  await page.addInitScript(release => { window.configureFixture = ({ defaults, handlers }) => {
    defaults.check_launcher_release = release;
    defaults.discard_launcher_release = null;
    handlers.download_launcher_release = () => { throw new Error('SHA-256 не совпадает'); };
  }; }, release);
  await start(page);
  const dialog = page.getByRole('dialog', { name: 'Обновление лаунчера' });
  await button(dialog, 'Скачать обновление').click();
  await expect(dialog.getByRole('alert')).toContainText('SHA-256 не совпадает');
  expect(await calls(page, 'download_launcher_release')).toEqual([{ version: 'v0.5.3' }]);
  await page.evaluate(() => { window.fixture.handlers.download_launcher_release = () => 'HostDeck-Launcher-0.5.3-windows-x64-setup.exe'; });
  await button(dialog, 'Скачать обновление').click();
  await expect(dialog).toContainText('контрольная сумма SHA-256 проверена');
  await expect(button(dialog, 'Установить обновление')).toBeEnabled();
  expect(await calls(page, 'install_launcher_release')).toHaveLength(0);
  await button(dialog, 'Позже').click();
  expect(await calls(page, 'discard_launcher_release')).toHaveLength(1);
});


test('installation asks for server shutdown and reports failures without closing the dialog', async ({ page }) => {
  await page.addInitScript(release => { window.configureFixture = ({ defaults, handlers, boot }) => {
    defaults.check_launcher_release = release;
    defaults.download_launcher_release = 'HostDeck-Launcher-0.5.3-windows-x64-portable.zip';
    boot.servers[0].status = 'running';
    handlers.install_launcher_release = () => { throw new Error('Закройте Minecraft'); };
  }; }, release);
  await start(page);
  const d = page.getByRole('dialog', { name: 'Обновление лаунчера' });
  await button(d, 'Скачать обновление').click();
  await button(d, 'Установить обновление').click();
  expect(await calls(page, 'install_launcher_release')).toHaveLength(0);
  await expect(d).toContainText('Остановить запущенные серверы');
  await button(d, 'Остановить серверы и установить').click();
  await expect(d).toBeVisible();
  await expect(d.getByRole('alert')).toContainText('Закройте Minecraft');
  expect(await calls(page, 'install_launcher_release')).toEqual([{ stopServers: true }]);
});

test('installing without running servers does not request server shutdown', async ({ page }) => {
  await page.addInitScript(release => { window.configureFixture = ({ defaults }) => {
    defaults.check_launcher_release = release;
    defaults.download_launcher_release = 'HostDeck-Launcher-0.5.3-windows-x64-setup.exe';
    defaults.install_launcher_release = null;
  }; }, release);
  await start(page);
  const d = page.getByRole('dialog', { name: 'Обновление лаунчера' });
  await button(d, 'Скачать обновление').click();
  await button(d, 'Установить обновление').click();
  await expect.poll(async () => (await calls(page, 'install_launcher_release')).length).toBe(1);
  expect(await calls(page, 'install_launcher_release')).toEqual([{ stopServers: false }]);
});
