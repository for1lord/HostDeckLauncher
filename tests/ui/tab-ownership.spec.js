import { test, expect, button, nav, start, calls } from './helpers.js';

test('overview owns lifecycle and core, properties own resources and game settings, backups own archives', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = (f) => {
    const server = f.boot.servers[0];
    server.status = 'running';
    f.handlers.save_server_properties_cmd = ({ props }) => {
      Object.assign(server, { port: Number(props['server-port']), maxPlayers: Number(props['max-players']) });
      return server;
    };
    f.handlers.update_server_cmd = ({ server: resources }) => Object.assign(server, resources);
    f.defaults.stop_server_cmd = f.defaults.start_server_cmd = f.defaults.send_server_command_cmd = null;
    f.defaults.backup_server_world_cmd = 'world.zip';
    f.handlers.backup_server_cmd = () => {
      const item = { file: 'test-server.zip', sizeMb: 4, mtime: 1 };
      server.backups.items = [item];
      return { item, server };
    };
  }; });
  await start(page); await nav(page, /^Серверы/);
  await expect(button(page, 'Остановить сервер')).toHaveCount(1);
  await expect(button(page, /Бэкап ZIP|Создать бэкап сервера/)).toHaveCount(0);
  await expect(page.getByLabel('Порт', { exact: true })).toHaveCount(0);
  await expect(page.getByLabel('Слоты игроков')).toHaveCount(0);

  await button(page, 'Свойства').click();
  await expect(button(page, /перезапустить/i)).toHaveCount(0);
  await page.getByLabel('Название сервера').fill('Edited JVM profile');
  await page.getByLabel('Порт сервера (TCP / UDP)').fill('25581');
  await page.getByLabel('Максимум игроков (слоты)').fill('37');
  await button(page, 'Сохранить настройки*').click();
  expect((await calls(page, 'save_server_properties_cmd')).at(-1)).toMatchObject({ serverId: 1, props: { 'server-port': '25581', 'max-players': '37' } });
  await button(page, 'Применить').click();
  const [{ server: resources }] = await calls(page, 'update_server_cmd');
  expect(resources.name).toBe('Edited JVM profile');
  expect(Object.keys(resources).sort()).toEqual(['cpuLimit', 'id', 'javaPath', 'jvmArgs', 'name', 'ramGb']);
  await button(page, 'Обзор').click();
  await expect(page.locator('.stage-sub')).toContainText('порт 25581 • слотов: 37');
  await button(page, 'Перезапустить').click();
  expect(await calls(page, 'stop_server_cmd')).toEqual([{ serverId: 1 }]);
  expect(await calls(page, 'start_server_cmd')).toEqual([{ serverId: 1 }]);

  await button(page, 'Консоль и краши').click();
  await expect(button(page, /^(Стоп|Старт|Перезапуск)$/)).toHaveCount(0);
  await page.getByRole('combobox', { name: 'Команда сервера' }).fill('list');
  await button(page, 'Отправить').click();
  expect(await calls(page, 'send_server_command_cmd')).toEqual([{ serverId: 1, command: 'list' }]);
  await button(page, 'Обзор').click();
  await button(page, 'резервную копию сервера').click(); // navigation, not an implicit backup
  expect(await calls(page, 'backup_server_cmd')).toHaveLength(0);
  await button(page, 'Создать бэкап сервера').click();
  await expect(page.getByText('test-server.zip', { exact: true })).toBeVisible();
  expect(await calls(page, 'backup_server_cmd')).toEqual([{ serverId: 1 }]);
  await nav(page, 'Миры');
  await button(page, 'Подробнее').click();
  await button(page.getByRole('dialog'), 'Бэкап измерения').click();
  expect(await calls(page, 'backup_server_world_cmd')).toEqual([{ serverId: 1, worldFolder: 'world', dimensionFolder: 'world' }]);
  expect(await calls(page, 'backup_server_cmd')).toHaveLength(1);
  await expect(button(page, 'Создать бэкап сервера')).toHaveCount(0);
});

test('invitations are copied from Network for the selected server, not the diagnostic port', async ({ page }) => {
  await page.addInitScript(() => {
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: {
      writeText: async (text) => { window.copiedInvite = text; },
    } });
    window.configureFixture = (f) => {
      Object.assign(f.boot.servers[1], { port: 25578, status: 'running' });
      f.boot.instances[0].companionServerId = 2;
      f.defaults.get_network_info = { lanIp: '10.0.0.5', wanIp: '192.0.2.1', tunnels: [
        { id: 'vpn', name: 'Test VPN', address: '10.5.0.2', installed: true, running: true },
        { id: 'other', name: 'Alias', address: '10.5.0.2', installed: true, running: true },
      ] };
    };
  });
  await start(page); await nav(page, /^Серверы/);
  await page.locator('.side-item').filter({ hasText: 'Paper QA' }).click();
  await expect(button(page, 'Копировать')).toHaveCount(0);
  await page.evaluate(() => window.fixture.emit('server-net-probe', { serverId: 2, port: 25578, wanOpen: false }));
  await button(page, 'Сеть и туннели').click();
  await expect(page.getByText('Test VPN · рекомендуемый')).toBeVisible();
  await expect(page.getByText('Порт закрыт', { exact: true })).toBeVisible();
  await expect(button(page, 'Скопировать адрес Alias')).toHaveCount(0);
  await page.getByLabel('Порт Minecraft для проверки').fill('25566');
  await button(page, 'Скопировать адрес Test VPN').click();
  expect(await page.evaluate(() => window.copiedInvite)).toBe('10.5.0.2:25578');
  await page.locator('.side-item').first().click();
  await button(page, 'Скопировать адрес LAN').click();
  expect(await page.evaluate(() => window.copiedInvite)).toBe('10.0.0.5:25565');
  expect(await calls(page, 'get_network_info')).toHaveLength(1); // not once per tab or server
  await button(page, 'Обновить сеть').click();
  expect(await calls(page, 'get_network_info')).toHaveLength(2);
  await nav(page, 'Профили');
  await expect(page.locator('.companion-strip')).toContainText('Test VPN 10.5.0.2:25578');
  const detections = (await calls(page, 'detect_tunnels_cmd')).length;
  await button(page, 'Дополнительные действия').click(); await button(page, 'Пакет для друга (.mrpack)').click();
  await expect(page.getByLabel('Адрес приглашения')).toHaveValue('10.5.0.2:25578');
  expect(await page.locator('#frAddr option').evaluateAll((opts) => opts.map((o) => o.value))).toEqual(['10.5.0.2:25578', '10.0.0.5:25578', '192.0.2.1:25578']);
  expect(await calls(page, 'detect_tunnels_cmd')).toHaveLength(detections);
});

test('changing servers releases the port probe UI and ignores a late result for the same port', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = (f) => {
    for (const server of f.boot.servers) Object.assign(server, { status: 'running', port: 25570 });
    f.defaults.get_network_info = { lanIp: '10.0.0.5', wanIp: '192.0.2.1', tunnels: [] };
    f.hold('probe_server_port_cmd');
  }; });
  await start(page); await nav(page, /^Серверы/); await button(page, 'Сеть и туннели').click();
  await button(page, 'Проверить порт').click();
  await page.locator('.side-item').filter({ hasText: 'Paper QA' }).click();
  await button(page, 'Проверить порт').click();
  await page.evaluate(() => {
    const [old, current] = window.fixture.pending.probe_server_port_cmd;
    const result = { port: 25570, tcpListening: true, udpFree: true, wanIp: '192.0.2.1' };
    current.resolve({ ...result, wanOpen: false });
    old.resolve({ ...result, wanOpen: true });
  });
  await expect(page.getByText('LAN · рекомендуемый')).toBeVisible();
  await expect(page.getByText('Порт закрыт', { exact: true })).toBeVisible();
  await expect(page.getByText('Открыт из интернета')).toHaveCount(0);
});

test('creation and import have one reachable home even for empty, collapsed collections', async ({ page }) => {
  await page.setViewportSize({ width: 640, height: 427 });
  await page.addInitScript(() => { window.configureFixture = (f) => {
    f.boot.instances = []; f.boot.servers = []; f.boot.settings.sidePanelCollapsed = true;
    f.defaults.pick_import_archive = null;
  }; });
  await start(page);
  await button(page, 'Развернуть панель').click();
  await expect(button(page.locator('.sidebar'), 'Создать профиль')).toBeInViewport({ ratio: 1 });
  await expect(button(page.locator('.sidebar'), 'Импорт сборки')).toBeInViewport({ ratio: 1 });
  await button(page, 'Свернуть панель').click();
  for (const action of ['Создать профиль', 'Импорт сборки']) {
    await expect(button(page, action)).toHaveCount(1);
    await expect(button(page.locator('.sidebar'), action)).toBeInViewport({ ratio: 1 });
  }
  await button(page, 'Импорт сборки').click();
  expect(await calls(page, 'pick_import_archive')).toHaveLength(1);
  await button(page, 'Создать профиль').click();
  await expect(page.getByRole('dialog')).toBeVisible(); await button(page, 'Отмена').click();
  await nav(page, 'Серверы');
  await expect(button(page, /Создать (выделенный )?сервер/)).toHaveCount(1);
  await button(page.locator('.sidebar'), 'Создать сервер').click();
  await expect(page.getByRole('dialog')).toHaveAccessibleName('Новый встроенный сервер');
});

test('opening a profile folder never opens the shared data root; content does not import new profiles', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = (f) => { f.defaults.open_data_dir = null; }; });
  await start(page);
  await button(page, 'Дополнительные действия').click(); await button(page, 'Открыть папку профиля').click();
  await button(page, /Контент \(/).click();
  await expect(button(page.locator('.main'), /Импорт/)).toHaveCount(0);
  await expect(button(page, 'Импорт сборки')).toHaveCount(1);
  await nav(page, 'Настройки'); await button(page, 'Открыть').click();
  expect(await calls(page, 'open_data_dir')).toEqual([{ instanceId: 'fabric-smp-1' }, { instanceId: null }]);
  expect(await calls(page, 'list_all_worlds_cmd')).toHaveLength(0);
});

test('a single automatic Downloads scan advances the profile browser queue', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = (f) => {
    const files = [1, 2].map((fileId) => ({ fileId, modName: `Pending ${fileId}`, fileName: `${fileId}.jar`, pageUrl: `https://example.invalid/${fileId}`, downloadUrl: `https://example.invalid/api/${fileId}` }));
    f.defaults.open_external_target = null;
    f.handlers.get_pending_cf_files = () => [...files];
    f.handlers.collect_all_pending_cf_from_downloads_cmd = () => {
      if (!f.ready || files.length !== 2) return [];
      files.shift(); return [{ instanceId: f.boot.instances[0].id, instanceName: 'QA', collected: 1, remainingCount: 1 }];
    };
    f.handlers.collect_pending_cf_from_downloads_cmd = () => ({ collected: 0, remaining: files });
  }; });
  await start(page); await button(page, /Контент \(/).click();
  await expect(page.getByText(/Если сайт не открывается во встроенном окне/)).toBeVisible();
  await button(page, 'Очередь').click();
  await page.evaluate(() => { window.fixture.ready = true; window.dispatchEvent(new Event('focus')); });
  await expect.poll(() => calls(page, 'open_external_target')).toEqual([{ target: 'https://example.invalid/1' }, { target: 'https://example.invalid/2' }]);
  expect(await calls(page, 'collect_pending_cf_from_downloads_cmd')).toHaveLength(0);
  await button(page, 'Проверить').click();
  expect(await calls(page, 'collect_pending_cf_from_downloads_cmd')).toEqual([{ instanceId: 'fabric-smp-1', recentHashesOnly: false }]);
});

test('one profile launch control serves the overview and 50/50 workflow; QuickPlay still targets a server', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = (f) => {
    f.defaults.launch_instance_cmd = null;
    f.defaults.list_installed_content_cmd = ['one.jar', 'two.jar'].map((file) => ({ file, enabled: true, sizeBytes: 300 }));
    f.handlers.set_content_enabled_batch_cmd = ({ files }) => files.length;
  }; });
  await start(page);
  const play = button(page.locator('.stage-head'), 'Играть');
  await expect(play).toBeVisible();
  await expect(button(page.locator('.srv-tabs-bar'), 'Играть')).toHaveCount(0);
  const name = await page.locator('.stage-title').boundingBox(), action = await play.boundingBox();
  expect(action.x).toBeCloseTo(name.x, 0);
  expect(action.y).toBeGreaterThan(name.y + name.height);
  await button(page, /Зайти на :/).click();
  await button(page, /Контент \(/).click(); await button(page, 'Диагностика').click(); await button(page, 'Поиск вылета 50/50').click();
  await expect(button(page, 'Крашится')).toBeVisible();
  await expect(button(page, 'Запустить тест')).toHaveCount(0);
  await expect(page.locator('.bisect-box')).toContainText('На вкладке «Обзор»');
  await button(page, 'Обзор').click(); await play.click();
  await button(page, /Контент \(/).click(); await button(page, 'Работает').click();
  await expect(page.locator('.bisect-box')).toContainText('two.jar');
  await button(page, 'Обзор').click();
  for (const [status, label] of [['preparing', 'Подготовка...'], ['running', 'Запущено']]) {
    await page.evaluate(status => window.fixture.emit('instance-status', { id: 'fabric-smp-1', status }), status);
    await expect(button(page.locator('.stage-head'), label)).toBeDisabled();
    await expect(button(page, /Зайти на :/)).toBeDisabled();
  }
  expect(await calls(page, 'launch_instance_cmd')).toEqual([
    { instanceId: 'fabric-smp-1', quickPlayServerId: 1 }, { instanceId: 'fabric-smp-1', quickPlayServerId: null },
  ]);
});

test('profile overview avoids duplicating the selected profile in the top bar while keeping context when the list is collapsed', async ({ page }) => {
  await start(page);
  const badge = page.locator('.topbar .mode-badge');
  await expect(badge).toHaveCount(0);
  await expect(page.locator('.stage-title')).toContainText('Fabric SMP');
  await button(page, 'Контент (0)').click();
  await expect(badge).toHaveCount(0);
  const collapse = button(page, 'Свернуть панель');
  await collapse.click();
  await expect(badge).toContainText('Fabric SMP');
});
