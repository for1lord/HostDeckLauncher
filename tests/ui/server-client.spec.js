import { test, expect, button, nav, start, calls, tickServers } from './helpers.js';

const cmd = 'create_client_from_server_cmd';
const create = page => button(page, 'Создать клиент из сборки');
const second = page => page.locator('.sidebar .side-item').filter({ hasText: 'Server Pack QA' });

async function openServer(page) {
  await page.addInitScript(() => { window.configureFixture = f => {
    f.boot.settings.autoUpdateMods = true;
    const server = f.boot.servers[1];
    Object.assign(server, { name: 'Server Pack QA', core: 'fabric', mcVersion: '1.20.1', loaderVersion: '0.16.10', status: 'running', port: 25568, linkedInstanceId: null });
    f.defaults.inspect_server_core_cmd = { state: 'detected', core: { name: 'fabric', mcVersion: '1.20.1', loaderVersion: '0.16.10' } };
    f.snapshot = { instance: { ...f.boot.instances[0], id: 'snapshot', name: `${server.name} (Клиент)`, mcVersion: server.mcVersion,
      loaderVersion: server.loaderVersion, sourceServerId: server.id, companionServerId: null }, copiedMods: 174, skippedServerMods: 6 };
    f.handlers.list_installed_content_cmd = ({ targetId }) => targetId === 'snapshot'
      ? [{ file: 'pinned.jar', enabled: true, sizeBytes: 100, sha1: 'a'.repeat(40), source: 'modrinth', projectId: 'tracked', versionId: 'old' }] : [];
    f.defaults.launch_instance_cmd = null;
    f.hold('create_client_from_server_cmd');
  }; });
  await start(page); await nav(page, /^Серверы/); await second(page).click();
}

test('one click on the selected server opens a separate client and Play keeps its exact mod versions', async ({ page }) => {
  await openServer(page);
  await button(page.locator('#coreSel'), 'neoforge').click(); // Uninstalled draft, not snapshot input.
  await create(page).click();
  await expect(button(page, 'Создание клиента…')).toBeDisabled();
  await expect(button(page, 'Перезапустить')).toBeDisabled();
  await tickServers(page);
  expect(await calls(page, cmd)).toEqual([{ serverId: 2 }]);
  await page.evaluate(() => { const f = window.fixture; f.pending.create_client_from_server_cmd[0].resolve(f.snapshot); });
  await expect(page.locator('.stage-title')).toHaveText('Server Pack QA (Клиент)');
  await expect(page.locator('.stage-sub')).toContainText('Minecraft 1.20.1 • fabric 0.16.10');
  await expect(page.locator('.stage-sub')).toContainText('Копия сборки S2');
  await expect(page.locator('.toast.ok')).toContainText('Модов скопировано: 174; пропущено серверных: 6');
  await expect(page.locator('.sidebar .side-item')).toHaveCount(3);
  await expect(button(page, 'Синхронизировать')).toHaveCount(0);
  await expect(button(page, 'Контент (1)')).toBeVisible();
  await button(page, 'Играть').click();
  expect(await calls(page, 'launch_instance_cmd')).toEqual([{ instanceId: 'snapshot', quickPlayServerId: null }]);
  // Sharing can use the original server's invitation; it must not create a writable companion link.
  await button(page, 'Дополнительные действия').click(); await button(page, 'Пакет для друга (.mrpack)').click();
  await expect(page.getByLabel('Адрес приглашения')).toHaveValue(/:25568$/);
  await button(page, 'Отмена').click();
  for (const c of ['get_catalog_versions', 'change_mod_version', 'install_catalog_item', 'sync_companion_server_cmd', 'install_server_core_cmd', 'stop_server_cmd']) {
    expect(await calls(page, c)).toEqual([]);
  }
});

test('a failed copy can be retried, and a late result never replaces another selected server', async ({ page }) => {
  await openServer(page); await create(page).click();
  await page.evaluate(() => window.fixture.pending.create_client_from_server_cmd[0].reject('Не скопировать mods/pack.jar'));
  await expect(page.locator('.toast.err')).toContainText('S2: Не скопировать mods/pack.jar');
  await create(page).click();
  await nav(page, 'Профили');
  await expect(page.locator('.sidebar .side-item')).toHaveCount(2);
  await nav(page, /^Серверы/); await expect(button(page, 'Создание клиента…')).toBeDisabled();
  await page.locator('.sidebar .side-item').first().click();
  await expect(create(page)).toBeEnabled();
  await page.evaluate(() => { const f = window.fixture; f.pending.create_client_from_server_cmd[1].resolve(f.snapshot); });
  await expect(page.getByRole('heading', { name: 'Состояние сервера' })).toBeVisible();
  await expect(page.locator('.toast.ok')).toContainText('Server Pack QA (Клиент)');
  expect(await calls(page, cmd)).toEqual([{ serverId: 2 }, { serverId: 2 }]);
  await nav(page, 'Профили');
  await expect(page.locator('.sidebar .side-item')).toHaveCount(3);
  await expect(page.locator('.stage-title')).not.toHaveText('Server Pack QA (Клиент)');
});

test('a staged pack needs a pinned loader; a mismatched launch artifact is not used silently', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = f => {
    f.boot.servers[0].loaderVersion = null;
    f.defaults.inspect_server_core_cmd = { state: 'missing' };
  }; });
  await start(page); await nav(page, /^Серверы/);
  await expect(create(page)).toBeDisabled();
  await expect(page.getByText('Для клиента нужна точная версия загрузчика.', { exact: false })).toBeVisible();
  await page.evaluate(() => { window.fixture.boot.servers[0].loaderVersion = '0.16.10'; }); await tickServers(page);
  await expect(create(page)).toBeEnabled(); // pack metadata suffices before first install
  await page.evaluate(() => { window.fixture.defaults.inspect_server_core_cmd = { state: 'mismatch', core: { name: 'fabric', mcVersion: '1.20.1' } }; });
  await page.locator('.sidebar .side-item').last().click();
  await expect(create(page)).toBeDisabled();
  await expect(page.getByText('Проверьте файл запуска ядра перед созданием клиента.')).toBeVisible();
  expect(await calls(page, cmd)).toEqual([]);
});
