import { test, expect, button, nav, start, calls, tickServers } from './helpers.js';

test('settings preserve a typed CurseForge key until Save; Apply enables the catalog', async ({ page }) => {
  await start(page); await nav(page, 'Настройки');
  const key = page.locator('#setCfKey');
  await key.pressSequentially('fixture-draft');
  await button(page, 'Показать').click();
  await expect(key).toHaveValue('fixture-draft');
  expect(await calls(page, 'update_settings')).toHaveLength(0);
  await button(page, 'Применить').click();
  await expect(button(page, 'Применить')).toHaveCount(0);
  await nav(page, 'Каталог'); await button(page, 'CurseForge').click();
  await expect(page.locator('.mod-card')).toHaveCount(24);
  expect((await calls(page, 'search_catalog')).at(-1).source).toBe('curseforge');
  await nav(page, 'Настройки');
  await expect(key).toHaveValue('fixture-draft');
  await key.fill(''); await button(page, 'Сохранить').click();
  await nav(page, 'Каталог'); await button(page, 'CurseForge').click();
  await expect(button(page, 'Сохранить ключ и загрузить')).toBeVisible();
});

test('new profile cannot submit an old loader version; dialogs trap focus and close on Escape', async ({ page }) => {
  await start(page);
  await page.evaluate(() => window.fixture.hold('list_loader_versions_cmd'));
  const opener = button(page, 'Создать профиль');
  await opener.click();
  const dialog = page.getByRole('dialog');
  await button(dialog, 'forge').click();
  await expect(button(dialog, 'Создать профиль')).toBeDisabled();
  await page.evaluate(() => {
    const { pending } = window.fixture;
    pending.list_loader_versions_cmd[1].resolve([{ version: 'forge-build', stable: true }]);
    pending.list_loader_versions_cmd[0].resolve([{ version: 'obsolete-fabric', stable: true }]);
  });
  await expect(page.locator('#newInstLver')).toHaveValue('forge-build');
  await button(dialog, 'vanilla').click();
  await expect(page.locator('#newInstLver')).toBeDisabled();
  await expect(page.locator('#newInstLver')).toHaveValue('');
  await button(dialog, 'Создать профиль').focus();
  await page.keyboard.press('Tab'); await page.keyboard.press('Tab');
  expect(await dialog.evaluate((d) => d.contains(document.activeElement))).toBe(true);
  await page.keyboard.press('Escape');
  await expect(opener).toBeFocused();
  await nav(page, 'Серверы');
  await button(page, 'Создать сервер').click();
  await expect(page.getByRole('dialog')).toHaveAccessibleName('Новый встроенный сервер');
  await button(page, 'Отмена').click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
});

test('profile content selection is limited to the visible folder and filter', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = ({ defaults, handlers }) => {
    defaults.list_installed_content_cmd = ['one.jar', 'two.jar'].map((file) => ({ file, enabled: true, sizeBytes: 300 }));
    handlers.delete_content_batch_cmd = ({ files }) => files.length;
  }; });
  await start(page); await button(page, /Контент \(/).click();
  await page.getByLabel('Выбрать one.jar').check();
  await page.getByPlaceholder('Фильтр по названию или .jar...').fill('two');
  await expect(page.getByLabel('Все', { exact: true })).not.toBeChecked();
  await expect(page.getByText(/Выбрано:/)).toHaveCount(0);
  await page.getByLabel('Все', { exact: true }).check();
  await button(page, 'Удалить').first().click();
  expect((await calls(page, 'delete_content_batch_cmd')).at(-1).files).toEqual(['two.jar']);
  await page.evaluate(() => window.fixture.hold('list_installed_content_cmd'));
  await button(page, 'Шейдеры').click(); await button(page, 'Датапаки').click();
  await page.evaluate(() => {
    const [old, current] = window.fixture.pending.list_installed_content_cmd;
    current.resolve([{ file: 'two-datapack.zip', enabled: true, sizeBytes: 5 }]);
    old.resolve([{ file: 'two-shader.zip', enabled: true, sizeBytes: 5 }]);
  });
  await expect(page.getByLabel('Выбрать two-datapack.zip')).toBeVisible();
  await button(page, 'Из каталога').click();
  expect((await calls(page, 'search_catalog')).at(-1)).toMatchObject({ projectType: 'datapack', mcVersion: '1.21.4' });
});

test('background status updates do not reset profile edits or start another profile', async ({ page }) => {
  await start(page);
  await page.locator('.srv-tabs-bar').getByRole('button', { name: 'Настройки' }).click();
  await page.getByLabel('Название профиля').fill('Edited profile');
  await page.evaluate(() => {
    const { handlers, emit, boot } = window.fixture;
    handlers.update_instance = ({ inst }) => inst;
    return emit('instance-status', { id: boot.instances[0].id, status: 'stopped', playTimeSec: 6200 });
  });
  await expect(page.getByLabel('Название профиля')).toHaveValue('Edited profile');
  await button(page, 'Сохранить').click();
  expect((await calls(page, 'update_instance')).at(-1).inst).toMatchObject({ name: 'Edited profile', playTimeSec: 6200 });
  await button(page, 'Обзор').click();
  await page.evaluate(() => window.fixture.hold('launch_instance_cmd'));
  await button(page, 'Играть').click();
  await expect(button(page, 'Играть')).toBeDisabled();
  await page.locator('.side-item').filter({ hasText: 'Forge QA' }).click();
  await page.evaluate(() => window.fixture.pending.launch_instance_cmd[0].resolve());
  await expect(page.locator('.stage-head .badge')).toHaveText('Остановлен');
});

test('worlds are not rescanned on metrics ticks; errors and source filters are distinct', async ({ page }) => {
  await start(page); await nav(page, 'Миры');
  await expect(page.getByText('SMP Companion World', { exact: true })).toBeVisible();
  await button(page, /Одиночные • Клиенты/).click(); await tickServers(page); await tickServers(page);
  await expect(page.getByText(/В папках saves клиентских/)).toBeVisible();
  expect(await calls(page, 'list_all_worlds_cmd')).toHaveLength(1);
  await page.evaluate(() => { window.fixture.handlers.list_all_worlds_cmd = () => { throw Error('read error'); }; });
  await button(page, 'Обновить').click();
  await expect(page.getByRole('alert')).toContainText('read error');
});

test('server change drops delete confirmation, pending console commands and stale properties', async ({ page }) => {
  await start(page); await nav(page, 'Серверы');
  await button(page, 'Удалить сервер').click();
  await page.locator('.side-item').filter({ hasText: 'Paper QA' }).click();
  await expect(page.getByText('Точно удалить?')).toHaveCount(0);
  await button(page, 'Удалить сервер').click();
  expect(await calls(page, 'delete_server_cmd')).toHaveLength(0);
  await button(page, 'Консоль и краши').click();
  await expect(page.locator('.console-input input')).toBeDisabled();
  await page.evaluate(() => {
    const { boot, emit } = window.fixture;
    return emit('servers-tick', boot.servers.map((s) => ({ ...s, status: 'running' })));
  });
  await page.locator('.console-input input').fill('list');
  await page.locator('.side-item').first().click();
  await expect(page.locator('.console-input input')).toHaveValue('');
  await button(page, 'Настройки (properties)').click();
  await button(page, 'Текст файла (raw)').click();
  await expect(page.locator('textarea')).toHaveValue(/motd=SMP Companion/);
  await page.evaluate(() => { window.fixture.handlers.get_server_properties_cmd = () => { throw Error('unreadable'); }; });
  await page.locator('.side-item').filter({ hasText: 'Paper QA' }).click();
  await expect(page.getByRole('alert')).toContainText('unreadable');
  await expect(button(page, 'Сохранить настройки')).toBeDisabled();
  await expect(page.locator('textarea')).toHaveCount(0);
});

test('compact console, server network settings and player accounts are usable', async ({ page }) => {
  await page.setViewportSize({ width: 640, height: 427 });
  await page.addInitScript(() => { window.configureFixture = ({ boot }) => { boot.servers[1].port = 25570; }; });
  await start(page); await nav(page, 'Серверы');
  await page.locator('.side-item').filter({ hasText: 'Paper QA' }).click();
  await button(page, 'Консоль и краши').click();
  const card = page.locator('.console-full-card');
  await card.evaluate((el) => { el.scrollTop = el.scrollHeight; });
  await expect(page.locator('.console-input')).toBeInViewport();
  await button(page, 'Сеть и туннели').click();
  const port = page.getByLabel('Порт Minecraft для проверки');
  await expect(port).toHaveValue('25570');
  await port.fill('25565'); await tickServers(page);
  await expect(port).toHaveValue('25565');
  await port.fill(''); await expect(button(page, 'Проверить порт')).toBeDisabled();
  await page.locator('.profile-pill').click();
  await expect(page.getByText('Сохранённые аккаунты (1)')).toBeVisible();
  await expect(button(page, /Загрузить PNG скин/)).toBeDisabled();
  await page.locator('#offNick').fill('bad name');
  await button(page, 'Создать').click();
  expect(await calls(page, 'login_offline')).toHaveLength(0);
});
