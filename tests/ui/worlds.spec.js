import { test, expect, button, nav, start, calls, tickServers } from './helpers.js';

test.use({ locale: 'ru-RU', timezoneId: 'UTC' });

// Realistic output of the native scanner (its on-disk layouts/ZIP/copies have separate Rust tests).
const configure = () => {
  window.configureFixture = (f) => {
    const [first, second] = f.boot.servers;
    f.boot.instances.find(i => i.id === 'forge').companionServerId = 2;
    second.name = 'Sodium Plus 2.2.11 (Сервер) — длинное название сборки';
    const makeWorld = (owner, name, root, parts) => {
      const serverPath = `D:/HostDeckData/servers/${owner.id}/`;
      return { name, folder: root, gameMode: 'Выживание', versionName: '1.20.1', hardcore: false,
        seed: '-3875143698836925411', lastPlayed: Date.UTC(2026, 11, 3, 12),
        sizeMb: parts.reduce((n, [, , size]) => n + size, 0), sourceKind: 'server',
        sourceId: String(owner.id), sourceName: owner.name, path: serverPath + root,
        dimensions: parts.map(([kind, folder, sizeMb]) => ({ kind, folder, path: serverPath + folder, sizeMb })),
      };
    };
    const solo = { name: 'New World', folder: 'New World', gameMode: 'Выживание', versionName: '1.20.1',
      hardcore: false, seed: '1451589227600903477', lastPlayed: Date.UTC(2026, 11, 3, 12), sizeMb: 41.6,
      sourceKind: 'instance', sourceId: 'forge', sourceName: 'Forge QA', path: 'D:/forge/saves/New World' };
    f.defaults.list_all_worlds_cmd = [solo,
      makeWorld(first, 'world', 'world', [['overworld', 'world', 12]]),
      makeWorld(second, 'world', 'world', [['overworld', 'world', 20], ['nether', 'world_nether', 9.3], ['end', 'world_the_end', 8]]),
      makeWorld(second, 'Arena', 'arena', [['overworld', 'arena', 10], ['end', 'arena/DIM1', 5]]),
    ];
    Object.assign(f.defaults, { open_external_target: null, backup_server_world_cmd: 'dimension.zip',
      backup_world_cmd: 'client.zip', transfer_server_world_to_instance_cmd: 'copied', transfer_world_to_server_cmd: { unchanged: false, previousPath: null } });
    f.handlers.preview_world_transfer_cmd = ({ serverId }) => ({
      target: serverId === 1 ? { levelFolder: 'island', replaceFolders: [] }
        : { levelFolder: 'world', replaceFolders: ['world', 'world_nether', 'world_the_end'] },
      serverPath: `D:/HostDeckData/servers/${serverId}`, historyPath: `D:/HostDeckData/backups/srv-${serverId}/worlds-before-transfer`,
      hasHistory: false, legacyFolders: serverId === 2 ? ['world-old-1796364280'] : [],
    });
    f.handlers.get_server_properties_cmd = ({ serverId }) => ({ ...f.defaults.get_server_properties_cmd, 'server-port': String(25560 + serverId) });
  };
};
const secondWorld = (page) => page.getByRole('article', { name: 'world', exact: true }).filter({ hasText: 'Sodium Plus' });

test('compact cards count logical maps; a long server badge cannot split or displace the date', async ({ page }) => {
  await page.addInitScript(configure);
  await start(page); await nav(page, 'Миры');
  await expect(button(page, 'Все миры (4)')).toHaveAttribute('aria-pressed', 'true');
  const card = secondWorld(page);
  const client = page.getByRole('article', { name: 'New World' });
  await expect(card).toContainText('37.3 MB');
  await expect(card.locator('.world-date')).toHaveText('03.12.2026');
  await expect(card).not.toContainText('world_nether');
  await expect(button(card, 'Подробнее')).toBeVisible();
  await expect(button(card, /Бэкап|В одиночную/)).toHaveCount(0);
  await expect(button(client, 'Подробнее')).toHaveCount(0);
  for (const size of [{ width: 1380, height: 860 }, { width: 960, height: 640 }]) {
    await page.setViewportSize(size);
    const info = await card.evaluate((el) => {
      const badge = el.querySelector('.badge'), date = el.querySelector('.world-date');
      const text = document.createRange(); text.selectNodeContents(date);
      const b = badge.getBoundingClientRect(), d = date.getBoundingClientRect(), c = el.getBoundingClientRect();
      return { lines: text.getClientRects().length, beside: d.left >= b.right && d.right <= c.right,
        badgeClipped: badge.scrollWidth > badge.clientWidth, tip: badge.getAttribute('data-tip'), height: c.height };
    });
    expect(info.lines).toBe(1);
    expect(info.beside).toBe(true);
    expect(info.badgeClipped).toBe(true);
    expect(info.tip).toContain('Sodium Plus 2.2.11 (Сервер) — длинное название сборки');
    const clientHeight = (await client.boundingBox()).height;
    expect(info.height).toBeLessThanOrEqual(clientHeight + 35);
  }
  await button(page, 'Миры серверов (3)').click();
  await expect(page.getByRole('article')).toHaveCount(3);
  await expect(page.getByRole('article', { name: 'Arena' })).toBeVisible();
  await button(page, 'Одиночные • Клиенты (1)').click();
  await expect(page.getByRole('article')).toHaveCount(1);
  await expect(client.getByRole('button')).toHaveCount(2);
  await expect(button(client, 'Выбрать иконку мира New World')).toBeVisible();
  await expect(button(client, 'На сервер')).toBeVisible();
  await expect(page.getByRole('combobox', { name: /На сервер|Сервер назначения/ })).toHaveCount(0);
  const opener = button(client, 'На сервер'); await opener.click();
  const dialog = page.getByRole('dialog', { name: 'На сервер: New World' });
  await expect(dialog.getByLabel('Сервер назначения')).toHaveValue('2'); // save's profile, not the active profile
  await button(dialog, 'Открыть папку мира').click();
  expect(await calls(page, 'open_external_target')).toEqual([{ target: 'D:/forge/saves/New World' }]);
  await button(dialog, 'Бэкап мира').click();
  expect(await calls(page, 'backup_world_cmd')).toEqual([{ instanceId: 'forge', worldFolder: 'New World' }]);
  await dialog.getByLabel('Сервер назначения').selectOption('1');
  await expect(dialog).toContainText('island');
  await button(dialog, 'Отмена').click(); await expect(opener).toBeFocused();
  await opener.click(); await button(dialog, 'Настройки сервера').click();
  await expect(page.getByLabel('Порт сервера (TCP / UDP)')).toHaveValue('25562');
  expect(await calls(page, 'transfer_world_to_server_cmd')).toHaveLength(0);
  expect(await calls(page, 'backup_server_world_cmd')).toHaveLength(0);
});

test('details use the chosen physical folder, server and target profile, then open that server’s editor', async ({ page }) => {
  await page.addInitScript(configure);
  await start(page); await nav(page, 'Миры');
  const opener = button(secondWorld(page), 'Подробнее');
  await opener.click();
  const detail = page.getByRole('dialog', { name: 'Подробнее: world' });
  await expect(detail).toContainText('Сервер #2 · Sodium Plus');
  await expect(detail.getByRole('radio', { name: /Обычный мир/ })).toBeChecked();
  await expect(detail.getByRole('radio')).toHaveCount(3);
  const nether = detail.getByRole('radio', { name: /Незер.*world_nether.*9.3 MB/ });
  await nether.check(); await tickServers(page);
  await expect(nether).toBeChecked();
  expect(await calls(page, 'list_all_worlds_cmd')).toHaveLength(1);
  await button(detail, 'Открыть папку').click();
  expect(await calls(page, 'open_external_target')).toEqual([{ target: 'D:/HostDeckData/servers/2/world_nether' }]);
  await button(detail, 'Бэкап измерения').click();
  expect(await calls(page, 'backup_server_world_cmd')).toEqual([{ serverId: 2, worldFolder: 'world', dimensionFolder: 'world_nether' }]);
  expect(await calls(page, 'backup_server_cmd')).toHaveLength(0);
  await detail.getByRole('radio', { name: /Энд.*world_the_end/ }).check();
  await detail.getByRole('combobox', { name: /в профиль/ }).selectOption('forge');
  await button(detail, 'В одиночную').click();
  expect(await calls(page, 'transfer_server_world_to_instance_cmd')).toEqual([{ serverId: 2, worldFolder: 'world', dimensionFolder: 'world_the_end', instanceId: 'forge' }]);
  await expect(detail.getByRole('radio', { name: /Энд/ })).toBeChecked();
  await page.keyboard.press('Escape');
  await expect(detail).not.toBeVisible(); await expect(opener).toBeFocused();

  // Independent map on the very same server. Its nested dimension stays in its own world.
  await button(page.getByRole('article', { name: 'Arena' }), 'Подробнее').click();
  const arena = page.getByRole('dialog', { name: 'Подробнее: Arena' });
  await arena.getByRole('radio', { name: /Энд.*arena\/DIM1/ }).check();
  await button(arena, 'Бэкап измерения').click();
  expect((await calls(page, 'backup_server_world_cmd')).at(-1)).toEqual({ serverId: 2, worldFolder: 'arena', dimensionFolder: 'arena/DIM1' });
  await button(arena, 'Настройки сервера').click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(page.getByLabel('Порт сервера (TCP / UDP)')).toHaveValue('25562');
  expect((await calls(page, 'get_server_properties_cmd')).at(-1)).toEqual({ serverId: 2 });
  expect(await calls(page, 'save_server_properties_cmd')).toHaveLength(0);
});

test('a dimensions-only server map counts once and offers only its two real folders', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = (f) => {
    const owner = f.boot.servers[1]; owner.name = 'Svaston';
    const path = `D:/HostDeckData/servers/${owner.id}/`;
    f.defaults.list_all_worlds_cmd = [{ name: 'world', folder: 'world', sourceKind: 'server',
      sourceId: String(owner.id), sourceName: owner.name, gameMode: 'Режим неизвестен', hardcore: false, sizeMb: 0,
      dimensions: [{ kind: 'nether', folder: 'world_nether', path: path + 'world_nether', sizeMb: 0 },
        { kind: 'end', folder: 'world_the_end', path: path + 'world_the_end', sizeMb: 0 }] }];
    Object.assign(f.defaults, { open_external_target: null, backup_server_world_cmd: 'nether.zip',
      transfer_server_world_to_instance_cmd: 'world_the_end' });
  }; });
  await start(page); await nav(page, 'Миры');
  await expect(button(page, 'Все миры (1)')).toHaveAttribute('aria-pressed', 'true');
  await expect(button(page, 'Одиночные • Клиенты (0)')).toBeVisible();
  await button(page, 'Миры серверов (1)').click();
  await expect(page.getByRole('article')).toHaveCount(1);
  const card = page.getByRole('article', { name: 'world', exact: true });
  await expect(card).toContainText('Измерений: 2');
  await expect(card).toContainText('Не распознан на диске');
  await expect(card.getByText('Папка', { exact: true })).toHaveCount(0);
  await button(card, 'Подробнее').click();
  const d = page.getByRole('dialog', { name: 'Подробнее: world' });
  await expect(d.getByRole('radio')).toHaveCount(2);
  await expect(d.getByRole('radio', { name: /Обычный мир/ })).toHaveCount(0);
  await expect(d.getByRole('radio', { name: /Незер.*world_nether/ })).toBeChecked();
  await button(d, 'Открыть папку').click();
  expect(await calls(page, 'open_external_target')).toEqual([{ target: 'D:/HostDeckData/servers/2/world_nether' }]);
  await button(d, 'Бэкап измерения').click();
  expect(await calls(page, 'backup_server_world_cmd')).toEqual([{ serverId: 2, worldFolder: 'world', dimensionFolder: 'world_nether' }]);
  await d.getByRole('radio', { name: /Энд.*world_the_end/ }).check();
  await d.getByLabel('Скопировать выбранное измерение в профиль').selectOption('forge');
  await button(d, 'В одиночную').click();
  expect(await calls(page, 'transfer_server_world_to_instance_cmd')).toEqual([{ serverId: 2, worldFolder: 'world', dimensionFolder: 'world_the_end', instanceId: 'forge' }]);
});

test('a running server stays one map; stopping refreshes its dimensions without changing the selection', async ({ page }) => {
  await page.addInitScript(configure);
  await start(page);
  await page.evaluate(() => {
    const f = window.fixture, owner = f.boot.servers[1];
    const full = f.defaults.list_all_worlds_cmd.find(w => w.sourceId === String(owner.id) && w.folder === 'world');
    // Two consecutive on-disk views of the same save, not two server identities.
    const dimensions = full.dimensions.filter(p => p.kind !== 'overworld');
    const partial = { ...full, path: undefined, gameMode: 'Режим неизвестен', versionName: null, seed: null, lastPlayed: null,
      sizeMb: dimensions.reduce((n, p) => n + p.sizeMb, 0), dimensions };
    f.handlers.list_all_worlds_cmd = () => [owner.status === 'stopped' ? full : partial];
    owner.status = 'running';
    return f.emit('servers-tick', f.boot.servers);
  });
  const status = (value) => page.evaluate(value => {
    const f = window.fixture; f.boot.servers[1].status = value;
    return f.emit('servers-tick', f.boot.servers);
  }, value);
  await nav(page, 'Миры');
  const card = secondWorld(page);
  await expect(button(page, 'Все миры (1)')).toBeVisible();
  await expect(card).toContainText('Измерений: 2');
  await button(card, 'Подробнее').click();
  const d = page.getByRole('dialog');
  const end = d.getByRole('radio', { name: /Энд.*world_the_end/ });
  const liveHint = d.getByText(/После остановки сервера список измерений обновится/);
  await expect(liveHint).toBeVisible();
  await end.check();
  await tickServers(page); await status('stopping'); await tickServers(page);
  await expect(d.getByRole('radio')).toHaveCount(2);
  expect(await calls(page, 'list_all_worlds_cmd')).toHaveLength(1);
  await status('stopped');
  await expect(d.getByRole('radio', { name: /Обычный мир/ })).toBeVisible();
  await expect(d.getByRole('radio')).toHaveCount(3);
  await expect(end).toBeChecked();
  await expect(liveHint).toHaveCount(0);
  await tickServers(page);
  await button(d, 'Закрыть').click();
  await expect(button(page, 'Все миры (1)')).toBeVisible();
  await expect(card).toContainText('Измерений: 3');
  expect(await calls(page, 'list_all_worlds_cmd')).toHaveLength(2);
});

test('a dimension disappearing on refresh never retargets actions to the primary folder', async ({ page }) => {
  await page.addInitScript(configure);
  await start(page); await nav(page, 'Миры');
  await button(secondWorld(page), 'Подробнее').click();
  const detail = page.getByRole('dialog');
  await detail.getByRole('radio', { name: /Незер/ }).check();
  await page.evaluate(() => window.fixture.hold('transfer_server_world_to_instance_cmd'));
  await button(detail, 'В одиночную').click();
  await expect(button(detail, 'Копирование…')).toBeDisabled();
  await expect(button(detail, 'Бэкап измерения')).toBeDisabled();
  await page.evaluate(() => {
    const f = window.fixture, world = f.defaults.list_all_worlds_cmd.find((w) => w.sourceId === '2' && w.folder === 'world');
    world.dimensions = world.dimensions.filter((d) => d.kind !== 'nether');
    f.pending.transfer_server_world_to_instance_cmd[0].resolve('copy');
  });
  await expect(detail.getByRole('status')).toContainText('Папка больше не найдена');
  await expect(button(detail, 'Бэкап измерения')).toBeDisabled();
  await expect(button(detail, 'Открыть папку')).toBeDisabled();
  await expect(button(detail, 'В одиночную')).toBeDisabled();
  await detail.getByRole('radio', { name: /Обычный мир/ }).check();
  await expect(button(detail, 'Бэкап измерения')).toBeEnabled();
  expect(await calls(page, 'backup_server_world_cmd')).toHaveLength(0);
});

test('details still offer folder backups and settings without a client profile; failed backups can be retried', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = (f) => {
    f.boot.instances = [];
    f.handlers.backup_server_world_cmd = () => { throw Error('Нет доступа к архиву'); };
  }; });
  await start(page); await nav(page, 'Миры');
  const opener = button(page, 'Подробнее');
  await opener.click();
  const detail = page.getByRole('dialog');
  await expect(detail.getByText(/сначала создайте клиентский профиль/)).toBeVisible();
  await expect(button(detail, 'В одиночную')).toHaveCount(0);
  const end = detail.getByRole('radio', { name: /Энд/ });
  await end.check(); await button(detail, 'Бэкап измерения').click();
  await expect(page.locator('.toast.err')).toContainText('Нет доступа к архиву');
  await expect(end).toBeChecked();
  await expect(button(detail, 'Бэкап измерения')).toBeEnabled();
  await expect(button(detail, 'Настройки сервера')).toBeEnabled();
  await button(detail, 'Закрыть').click(); await expect(opener).toBeFocused();
});


test('client transfer confirms the exact target and displaced folders once, even on repeated clicks', async ({ page }) => {
  await page.addInitScript(configure); await start(page); await nav(page, 'Миры');
  await page.evaluate(() => window.fixture.hold('transfer_world_to_server_cmd'));
  const opener = button(page.getByRole('article', { name: 'New World' }), 'На сервер'); await opener.click();
  const d = page.getByRole('dialog'), submit = button(d, 'Скопировать на сервер');
  await expect(d).toContainText('world, world_nether, world_the_end');
  await expect(submit).toBeDisabled(); await expect(d.getByRole('checkbox')).not.toBeChecked();
  await d.getByText('Где предыдущие версии?').click();
  await expect(d).toContainText('world-old-1796364280'); await button(d, 'Папка сервера').click();
  expect(await calls(page, 'open_external_target')).toEqual([{ target: 'D:/HostDeckData/servers/2' }]);
  await d.getByRole('checkbox').check(); await tickServers(page);
  await expect(submit).toBeEnabled(); expect(await calls(page, 'preview_world_transfer_cmd')).toHaveLength(1);
  await d.getByLabel('Сервер назначения').selectOption('1'); await expect(d).toContainText('island');
  await d.getByLabel('Сервер назначения').selectOption('2'); await expect(d.getByRole('checkbox')).not.toBeChecked();
  expect(await calls(page, 'transfer_world_to_server_cmd')).toEqual([]);
  await d.getByRole('checkbox').check(); await submit.evaluate(el => { el.click(); el.click(); });
  await expect(button(d, 'Копирование…')).toBeDisabled(); await expect(d.getByRole('combobox')).toBeDisabled();
  await page.keyboard.press('Escape'); await expect(d).toBeVisible();
  expect(await calls(page, 'transfer_world_to_server_cmd')).toEqual([{ instanceId: 'forge', worldFolder: 'New World', serverId: 2,
    expected: { levelFolder: 'world', replaceFolders: ['world', 'world_nether', 'world_the_end'] } }]);
  await page.evaluate(() => window.fixture.pending.transfer_world_to_server_cmd[0].resolve({ unchanged: false, previousPath: 'D:/backups/previous' }));
  await expect(d.getByRole('status')).toContainText('Мир скопирован'); await expect(submit).toHaveCount(0);
  await button(d, 'Открыть предыдущую версию').click();
  expect((await calls(page, 'open_external_target')).at(-1)).toEqual({ target: 'D:/backups/previous' });
  await button(d, 'Готово').click(); await expect(opener).toBeFocused();
  expect(await calls(page, 'list_all_worlds_cmd')).toHaveLength(2);
});

test('late previews cannot authorize another destination; running, removed and missing targets never submit', async ({ page }) => {
  await page.addInitScript(configure); await start(page); await nav(page, 'Миры');
  await page.evaluate(() => window.fixture.hold('preview_world_transfer_cmd'));
  await button(page.getByRole('article', { name: 'New World' }), 'На сервер').click();
  const d = page.getByRole('dialog'), select = d.getByLabel('Сервер назначения'), submit = button(d, 'Скопировать на сервер');
  await expect(select).toHaveValue('2'); await select.selectOption('1'); await expect(submit).toBeDisabled();
  await expect.poll(async () => (await calls(page, 'preview_world_transfer_cmd')).length).toBe(2);
  await page.evaluate(() => {
    const pending = window.fixture.pending.preview_world_transfer_cmd;
    const p = { target: { levelFolder: 'island', replaceFolders: [] }, historyPath: 'hist', hasHistory: false, serverPath: 'srv', legacyFolders: [] };
    pending[1].resolve(p); pending[0].resolve({ ...p, target: { levelFolder: 'wrong', replaceFolders: ['wrong'] } });
  });
  await expect(submit).toBeEnabled(); await expect(d).toContainText('island'); await expect(d).not.toContainText('wrong');
  await page.evaluate(() => { window.fixture.boot.servers[0].status = 'running'; }); await tickServers(page);
  await expect(submit).toBeDisabled(); await expect(d).toContainText('Сначала остановите сервер');
  await page.evaluate(() => window.fixture.boot.servers.shift()); await tickServers(page);
  await expect(submit).toBeDisabled();
  await page.evaluate(() => { window.fixture.boot.servers = []; }); await tickServers(page);
  await expect(d).toContainText('сначала создайте сервер'); await expect(submit).toBeDisabled();
  await expect(button(d, 'Бэкап мира')).toBeEnabled(); await page.keyboard.press('Escape');
  expect(await calls(page, 'transfer_world_to_server_cmd')).toEqual([]);
});

test('a refused replacement refreshes its preview and approval; an identical copy has a clear no-op result', async ({ page }) => {
  await page.addInitScript(configure); await start(page); await nav(page, 'Миры');
  await page.evaluate(() => { window.fixture.handlers.transfer_world_to_server_cmd = () => { throw Error('Назначение изменилось'); }; });
  await button(page.getByRole('article', { name: 'New World' }), 'На сервер').click();
  const d = page.getByRole('dialog'), submit = button(d, 'Скопировать на сервер');
  await d.getByRole('checkbox').check(); await submit.click();
  await expect(d.getByRole('alert')).toContainText('Назначение изменилось');
  await expect(d.getByRole('checkbox')).not.toBeChecked(); await expect(submit).toBeDisabled();
  await page.evaluate(() => { window.fixture.handlers.transfer_world_to_server_cmd = () => ({ unchanged: true, previousPath: null }); });
  await d.getByRole('checkbox').check(); await submit.click();
  await expect(d.getByRole('status')).toContainText('Новая копия не создана');
  await expect(button(d, 'Открыть предыдущую версию')).toHaveCount(0);
  expect(await calls(page, 'list_all_worlds_cmd')).toHaveLength(1); // unchanged disk needs no rescan
});
