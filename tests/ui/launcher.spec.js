import { catalogNav, openCatalogControls, openCatalogMenu, catalogChoice, test, expect, button, nav, start, calls, tickServers } from './helpers.js';

test('only Settings edits the CurseForge key; auto-save enables the catalog', async ({ page }) => {
  await start(page); await nav(page, 'Настройки');
  const key = page.locator('#setCfKey');
  await key.pressSequentially('fixture-draft');
  await button(page, 'Показать').click();
  await expect(key).toHaveValue('fixture-draft');
  await expect.poll(async () => (await calls(page, 'update_settings')).length).toBe(1);
  await catalogNav(page); await catalogChoice(page, 'CurseForge');
  await expect(page.locator('.mod-card')).toHaveCount(24);
  expect((await calls(page, 'search_catalog')).at(-1).source).toBe('curseforge');
  await nav(page, 'Настройки');
  await expect(key).toHaveValue('fixture-draft');
  await key.fill(''); await key.press('Tab');
  await expect.poll(async () => (await calls(page, 'update_settings')).length).toBe(2);
  await catalogNav(page); await catalogChoice(page, 'CurseForge');
  await expect(button(page, 'Настроить CurseForge')).toBeVisible();
  await expect(page.locator('.catalog-grid input')).toHaveCount(0);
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
  await button(page, 'Настройки профиля').click();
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
  await button(page, 'Другие действия сервера').click();
  await button(page, 'Удалить сервер').click();
  await expect(page.getByRole('dialog')).toBeVisible();
  await button(page.getByRole('dialog'), 'Отмена').click();
  await page.locator('.side-item').filter({ hasText: 'Paper QA' }).click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await button(page, 'Другие действия сервера').click();
  await button(page, 'Удалить сервер').click();
  await button(page.getByRole('dialog'), 'Отмена').click();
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
  await button(page, 'Свойства').click();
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
  await page.getByRole('menuitem', { name: 'Управление аккаунтами и скином' }).click();
  await expect(page.getByText('Сохранённые аккаунты (1)')).toBeVisible();
  await expect(button(page, /Загрузить PNG скин/)).toBeDisabled();
  await page.locator('#offNick').fill('bad name');
  await button(page, 'Создать').click();
  expect(await calls(page, 'login_offline')).toHaveLength(0);
});

test('account pill menu switches saved profiles and plus opens profile creation', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = ({ boot, handlers }) => {
    boot.accounts.push({ id: 'alt', kind: 'offline', username: 'AltPlayer', uuid: '1'.repeat(32), skinVariant: 'classic', active: false });
    handlers.select_account = ({ id }) => boot.accounts.map(a => ({ ...a, active: a.id === id }));
  }; });
  await start(page);
  const pill = page.locator('.profile-pill');
  await pill.click();
  const menu = page.getByRole('menu', { name: 'Профили игрока' });
  await expect(menu).toBeVisible();
  await expect(menu.getByRole('menuitemradio')).toHaveCount(2);
  await menu.getByRole('menuitemradio', { name: /AltPlayer/ }).click();
  await expect(menu).toHaveCount(0);
  expect(await calls(page, 'select_account')).toEqual([{ id: 'alt' }]);
  await expect(pill).toContainText('AltPlayer');
  await expect(pill).toContainText('OFF');
  await pill.click();
  await page.getByRole('button', { name: 'Создать профиль игрока', exact: true }).click();
  await expect(page.getByText('Добавить профиль игрока')).toBeVisible();
  await expect(page.locator('#offNick')).toBeFocused();
});

test('detect the Fabric launch jar behind a Paper configuration; repair it without changing Minecraft or starting the server', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = (f) => {
    Object.assign(f.boot.servers[0], { core: 'paper', mcVersion: '1.20.1', loaderVersion: null });
    f.defaults.inspect_server_core_cmd = { state: 'mismatch', core: { name: 'fabric', mcVersion: '1.20.1', loaderVersion: '0.20.1' } };
    // Even if a provider omits the existing version, switching core must not silently upgrade a world.
    f.defaults.list_server_versions_cmd = ['1.21.4'];
    f.hold('install_server_core_cmd');
  }; });
  await start(page); await nav(page, 'Серверы');
  const notice = page.locator('.core-detection');
  await expect(notice).toContainText('На диске: Fabric 1.20.1');
  await expect(notice).toContainText('В настройках: Paper 1.20.1');
  await button(page, 'Моды и плагины').click();
  await expect(notice).toContainText('В настройках: Paper');
  await expect(button(page, 'Моды')).toHaveAttribute('aria-pressed', 'true'); // actual Fabric artifact
  await expect(button(page, 'Из каталога')).toBeDisabled();
  await button(page, 'Обзор').click();
  await tickServers(page);
  expect(await calls(page, 'inspect_server_core_cmd')).toHaveLength(1);
  await expect(page.getByLabel('Версия MC', { exact: true })).toHaveValue('1.20.1');
  await button(page, 'Запустить сервер').click();
  await expect(page.locator('.toast.err').filter({ hasText: 'Запуск отменён' })).toBeVisible();
  expect(await calls(page, 'start_server_cmd')).toHaveLength(0);
  await button(page, 'Установить ядро').click();
  await expect(button(page, 'Запустить сервер')).toBeDisabled();
  expect(await calls(page, 'install_server_core_cmd')).toEqual([{ serverId: 1, core: 'paper', mcVersion: '1.20.1', loaderVersion: null, eula: true }]);
  await page.evaluate(() => window.fixture.pending.install_server_core_cmd[0].reject('Повреждённый JAR'));
  await expect(page.locator('.toast.err').filter({ hasText: 'Повреждённый JAR' })).toBeVisible();
  await expect(notice).toContainText('На диске: Fabric');
  await button(page, 'Установить ядро').click();
  await page.evaluate(() => {
    const f = window.fixture;
    f.defaults.inspect_server_core_cmd = { state: 'detected', core: { name: 'paper', mcVersion: '1.20.1', loaderVersion: null } };
    f.pending.install_server_core_cmd[1].resolve(f.boot.servers[0]); // same id/core/MC, new bytes on disk
  });
  await expect(notice).toContainText('На диске: Paper 1.20.1');
  await expect(notice).not.toContainText('В настройках:');
  await expect(button(page, 'Запустить сервер')).toBeEnabled();
});

test('an old server core inspection cannot overwrite the newly selected server', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = (f) => f.hold('inspect_server_core_cmd'); });
  await start(page); await nav(page, 'Серверы');
  await page.locator('.side-item').filter({ hasText: 'Paper QA' }).click();
  await expect.poll(async () => (await calls(page, 'inspect_server_core_cmd')).map((v) => v.serverId)).toEqual([1, 2]);
  await page.evaluate(() => {
    const [first, second] = window.fixture.pending.inspect_server_core_cmd;
    second.resolve({ state: 'detected', core: { name: 'paper', mcVersion: '1.21.1', loaderVersion: null } });
    first.resolve({ state: 'invalid' });
  });
  await expect(page.locator('.core-detection')).toContainText('На диске: Paper 1.21.1');
});

test('switching from Fabric to Paper keeps the version; an install stays bound to its stopped server across navigation', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = (f) => {
    Object.assign(f.boot.servers[0], { core: 'fabric', mcVersion: '1.20.1', status: 'running' });
    f.defaults.list_server_versions_cmd = ['1.21.4'];
    f.hold('install_server_core_cmd');
  }; });
  await start(page); await nav(page, /^Серверы/);
  await button(page, 'paper').click();
  await expect(button(page, 'Установить ядро')).toBeDisabled();
  expect(await calls(page, 'install_server_core_cmd')).toHaveLength(0);
  await page.evaluate(() => { window.fixture.boot.servers[0].status = 'stopped'; });
  await tickServers(page);
  await expect(page.getByLabel('Версия MC', { exact: true })).toHaveValue('1.20.1');
  await button(page, 'Установить ядро').click();
  await nav(page, 'Миры'); await nav(page, 'Серверы');
  await expect(button(page, 'Установка...')).toBeDisabled();
  await expect(button(page, 'Запустить сервер')).toBeDisabled();
  await page.locator('.side-item').filter({ hasText: 'Paper QA' }).click();
  await expect(button(page, 'Установить ядро')).toBeEnabled();
  await page.evaluate(() => {
    const f = window.fixture;
    Object.assign(f.boot.servers[0], { core: 'paper', loaderVersion: null, command: ['java', '-jar', 'server.jar', 'nogui'] });
    f.handlers.inspect_server_core_cmd = ({ serverId }) => ({ state: 'detected', core: { name: 'paper', mcVersion: f.boot.servers[serverId - 1].mcVersion, loaderVersion: null } });
    f.pending.install_server_core_cmd[0].resolve(f.boot.servers[0]);
  });
  await expect(page.locator('.side-item.active .side-item-title')).toHaveText('Paper QA');
  expect(await calls(page, 'install_server_core_cmd')).toEqual([{ serverId: 1, core: 'paper', mcVersion: '1.20.1', loaderVersion: null, eula: true }]);
  expect(await calls(page, 'start_server_cmd')).toHaveLength(0);
  await page.locator('.side-item').first().click();
  await expect(page.locator('.core-detection')).toContainText('На диске: Paper 1.20.1');
});
