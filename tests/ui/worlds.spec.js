import { test, expect, button, nav, start, calls, tickServers } from './helpers.js';

test.use({ locale: 'ru-RU', timezoneId: 'UTC' });

// Realistic output of the native scanner (its on-disk layouts/ZIP/copies have separate Rust tests).
const configure = () => {
  window.configureFixture = (f) => {
    const [first, second] = f.boot.servers;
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
      backup_world_cmd: 'client.zip', transfer_server_world_to_instance_cmd: 'copied', transfer_world_to_server_cmd: null });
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
        badgeClipped: badge.scrollWidth > badge.clientWidth, title: badge.title, height: c.height };
    });
    expect(info.lines).toBe(1);
    expect(info.beside).toBe(true);
    expect(info.badgeClipped).toBe(true);
    expect(info.title).toContain('Sodium Plus 2.2.11 (Сервер) — длинное название сборки');
    const clientHeight = (await client.boundingBox()).height;
    expect(info.height).toBeLessThanOrEqual(clientHeight + 35);
  }
  await button(page, 'Миры серверов (3)').click();
  await expect(page.getByRole('article')).toHaveCount(3);
  await expect(page.getByRole('article', { name: 'Arena' })).toBeVisible();
  await button(page, 'Одиночные • Клиенты (1)').click();
  await expect(page.getByRole('article')).toHaveCount(1);
  await button(client, 'Открыть папку мира').click();
  expect(await calls(page, 'open_external_target')).toEqual([{ target: 'D:/forge/saves/New World' }]);
  await button(client, 'Бэкап мира').click();
  expect(await calls(page, 'backup_world_cmd')).toEqual([{ instanceId: 'forge', worldFolder: 'New World' }]);
  await page.getByRole('combobox', { name: /На сервер/ }).selectOption('2');
  await button(client, 'На сервер').click();
  expect(await calls(page, 'transfer_world_to_server_cmd')).toEqual([{ instanceId: 'forge', worldFolder: 'New World', serverId: 2 }]);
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
