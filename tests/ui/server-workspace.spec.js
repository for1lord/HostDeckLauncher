import { test, expect, button, nav, start, calls, tickServers } from './helpers.js';

const openServers = async (page) => { await start(page); await nav(page, /^Серверы/); };
const commandInput = (page) => page.getByRole('combobox', { name: 'Команда сервера' });
const options = (page) => page.getByRole('listbox', { name: 'Подсказки команд' });
const sent = (page) => calls(page, 'send_server_command_cmd');

async function openRunningConsole(page) {
  await page.addInitScript(() => { window.configureFixture = (f) => {
    f.boot.servers[0].status = 'running';
    f.defaults.send_server_command_cmd = null;
  }; });
  await openServers(page); await button(page, 'Консоль и краши').click();
}

test('server identity has one visible home and follows selection with the sidebar collapsed', async ({ page }) => {
  const name = 'Мой сервер HostDeck';
  await page.addInitScript((name) => { window.configureFixture = (f) => {
    Object.assign(f.boot.servers[0], { name, core: 'paper', port: 25580, maxPlayers: 5 });
    f.defaults.inspect_server_core_cmd = { state: 'mismatch', core: { name: 'fabric', mcVersion: '1.20.1' } };
  }; }, name);
  await openServers(page);
  const identity = page.getByText(name, { exact: true });
  await expect(identity).toHaveCount(1);
  await expect(page.locator('.side-item.active .side-item-title')).toHaveText(name);
  await expect(page.locator('.topbar .mode-badge')).toHaveCount(0); // not the active client either
  await expect(page.locator('.stage-sub')).toContainText('Fabric 1.20.1 (не совпадает с настройками) • порт 25580 • слотов: 5');
  await button(page, 'Консоль и краши').click();
  await expect(identity).toHaveCount(1);
  await button(page, 'Свернуть панель').click();
  await page.setViewportSize({ width: 640, height: 427 }); // generic client badge is hidden at this width
  const badge = page.locator('.topbar .mode-badge');
  await expect(identity).toHaveCount(1); await expect(identity).toBeInViewport({ ratio: 1 });
  await expect(badge).toContainText(name);
  await button(page.locator('.sidebar'), 'Paper QA (S2)').click();
  await expect(badge).toContainText('Paper QA'); await expect(identity).toHaveCount(0);
  await button(page, 'Развернуть панель').click();
  await expect(badge).toHaveCount(0);
  await expect(page.getByText('Paper QA', { exact: true })).toHaveCount(1);
});

test('All properties presents eight unique essentials first; filters and raw share the same values', async ({ page }) => {
  const basicLabels = [
    'Максимум игроков (слоты)', 'Режим игры по умолчанию', 'Сложность мира', 'PvP (урон между игроками)',
    'Белый список игроков (white-list)', 'Порт сервера (TCP / UDP)', 'Макс. дальность прорисовки чанков', 'Дальность симуляции (прогрузки) чанков',
  ];
  const stored = { 'max-players': '37', gamemode: 'survival', difficulty: 'hard', pvp: 'true', 'white-list': 'true',
    'server-port': '25572', 'view-distance': '12', 'simulation-distance': '6', 'custom.flag': 'keep=me' };
  await page.addInitScript((stored) => { window.configureFixture = (f) => {
    f.defaults.get_server_properties_cmd = stored;
    f.handlers.save_server_properties_cmd = ({ serverId }) => f.boot.servers.find(s => s.id === serverId);
  }; }, stored);
  await openServers(page); await button(page, 'Свойства').click();
  const fields = page.locator('.props-scroll');
  const builtInGroups = fields.locator('.card').filter({ hasNot: page.getByRole('heading', { name: /^(Дополнительные и нестандартные параметры|Ресурсы сервера и JVM)/ }) });
  const labels = builtInGroups.locator('.prop-label'), basic = builtInGroups.first();
  await expect(button(page, 'Все разделы')).toHaveAttribute('aria-pressed', 'true');
  await expect(basic.getByRole('heading')).toContainText('Основные');
  await expect(basic.locator('.prop-label')).toHaveText(basicLabels);
  // No extra key caption on any kind of built-in editor. A custom key is still its field's name.
  await expect(fields.getByText(/^(?:max-players|gamemode|difficulty|pvp|white-list|server-port|view-distance|simulation-distance|motd)$/)).toHaveCount(0);
  await expect(fields.getByText('custom.flag', { exact: true })).toBeVisible();
  const all = await labels.allTextContents();
  expect(all.length).toBeGreaterThan(basicLabels.length);
  expect(new Set(all).size).toBe(all.length);
  const mode = page.getByRole('combobox', { name: 'Режим игры по умолчанию' });
  await mode.selectOption('creative');
  await button(page, 'Геймплей и правила').click();
  await expect(fields.getByRole('heading', { name: /Основные/ })).toHaveCount(0);
  await expect(mode).toHaveValue('creative');
  await expect(labels).toContainText(basicLabels.slice(1, 4));
  await button(page, 'Сеть и безопасность').click();
  await expect(page.getByRole('spinbutton', { name: 'Порт сервера (TCP / UDP)' })).toHaveValue('25572');
  await expect(page.getByRole('switch', { name: /^Белый список игроков/ })).toHaveAttribute('aria-checked', 'true');
  await button(page, 'Чанки и нагрузка').click();
  await expect(labels).toContainText(basicLabels.slice(6));
  await expect(page.getByRole('slider', { name: /^Дальность симуляции/ })).toHaveValue('6');
  await fields.evaluate(el => { el.scrollTop = el.scrollHeight; });
  await button(page, 'Все разделы').click();
  await expect(basic.getByRole('heading')).toBeInViewport({ ratio: 1 });
  const search = page.getByPlaceholder(/^Поиск настройки/);
  await search.fill('VIEW-DISTANCE'); await expect(labels).toHaveText([basicLabels[6]]);
  await search.fill('Watchdog'); await expect(labels).toHaveText(['Таймаут зависшего тика Watchdog (мс)']);
  await search.fill(''); await expect(basic.locator('.prop-label')).toHaveText(basicLabels);
  await button(page, 'Текст файла (raw)').click();
  await expect(page.locator('textarea')).toHaveValue(/gamemode=creative/);
  await expect(page.locator('textarea')).toHaveValue(/custom.flag=keep=me/);
  expect(await calls(page, 'save_server_properties_cmd')).toEqual([]);
  await button(page, 'Сохранить настройки*').click();
  expect(await calls(page, 'save_server_properties_cmd')).toEqual([{ serverId: 1, props: { ...stored, gamemode: 'creative' } }]);
});

test('live command and argument completion inserts without sending and leaves Enter and history intact', async ({ page }) => {
  await openRunningConsole(page);
  const input = commandInput(page), list = options(page);
  await input.fill('/gam');
  await expect(list.locator('code')).toHaveText(['gamemode', 'gamerule']);
  await input.press('Tab'); await expect(input).toHaveValue('/gamemode ');
  await expect(list.locator('code')).toHaveText(['survival', 'creative', 'adventure', 'spectator']);
  await input.press('ArrowDown');
  await expect(list.getByRole('option', { selected: true })).toContainText('creative');
  await input.press('Tab'); await expect(input).toHaveValue('/gamemode creative ');
  await list.getByRole('option', { name: /@a Все игроки/ }).click();
  await expect(input).toBeFocused(); await expect(input).toHaveValue('/gamemode creative @a');
  await expect(list).toHaveCount(0); expect(await sent(page)).toEqual([]);
  await input.press('Enter');
  await expect(input).toHaveValue('');
  expect(await sent(page)).toEqual([{ serverId: 1, command: 'gamemode creative @a' }]);

  await input.fill('sto'); await list.getByRole('option', { name: /^stop/ }).click();
  await expect(input).toHaveValue('stop'); expect(await sent(page)).toHaveLength(1);
  await input.fill('time set n'); await expect(list.locator('code')).toHaveText(['night', 'noon']);
  await input.press('Escape'); await expect(list).toHaveCount(0);
  await input.press('ArrowUp'); await expect(input).toHaveValue('/gamemode creative @a');
  await expect(list).toHaveCount(0);
  await input.press('ArrowDown'); await expect(input).toHaveValue('time set n');
  await input.fill('plugin:notice Alex /spawn'); await expect(list).toHaveCount(0);
  await button(page, 'Отправить').click();
  expect((await sent(page)).at(-1)).toEqual({ serverId: 1, command: 'plugin:notice Alex /spawn' });
});

test('hints follow the actual core, reset on server switch, and never send from a stopped console', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = (f) => {
    for (const s of f.boot.servers) Object.assign(s, { core: 'purpur', status: 'running' });
    f.handlers.inspect_server_core_cmd = ({ serverId }) => serverId === 1
      ? { state: 'mismatch', core: { name: 'vanilla', mcVersion: '1.21.1' } } : { state: 'unknown' };
    f.defaults.send_server_command_cmd = null;
    f.boot.servers[1].quickCommands = ['whitelist add '];
  }; });
  await openServers(page);
  await expect(page.locator('.stage-sub')).toContainText('Vanilla');
  await button(page, 'Консоль и краши').click();
  const input = commandInput(page), list = options(page);
  await input.fill('/tp'); await expect(list.locator('code')).toHaveText(['tp']);
  await page.locator('.side-item').filter({ hasText: 'Paper QA' }).click();
  await expect(input).toHaveValue(''); await expect(list).toHaveCount(0);
  await input.fill('/tp'); await expect(list.locator('code')).toHaveText(['tp', 'tps']);
  await input.fill('/tps'); await input.press('Enter'); await expect(input).toHaveValue('');
  expect(await sent(page)).toEqual([{ serverId: 2, command: 'tps' }]);
  await button(page, 'whitelist add ').click();
  await expect(input).toHaveValue('whitelist add '); await expect(input).toBeFocused();
  await expect(input).toHaveAccessibleDescription('whitelist add <ник>');
  await input.fill('gamerule keepInventory '); await expect(list.locator('code')).toHaveText(['true', 'false']);
  await tickServers(page); await expect(list.locator('code')).toHaveText(['true', 'false']);
  await page.evaluate(() => { window.fixture.boot.servers[1].status = 'stopped'; }); await tickServers(page);
  await expect(list).toHaveCount(0); await expect(input).toBeDisabled();
  await expect(button(page, 'Отправить')).toBeDisabled(); expect(await sent(page)).toHaveLength(1);
  await page.locator('.side-item').first().click();
  await input.press('ArrowUp'); await expect(input).toHaveValue('');
});

test('a pending send does not erase newer input and a failed manual command stays editable', async ({ page }) => {
  await openRunningConsole(page);
  await page.evaluate(() => window.fixture.hold('send_server_command_cmd'));
  const input = commandInput(page);
  await input.fill('/say First /spawn'); await input.press('Enter');
  await input.press('Enter');
  expect(await sent(page)).toEqual([{ serverId: 1, command: 'say First /spawn' }]);
  await input.fill('//wand'); // plugin-specific double slash is not a chat prefix
  await expect(options(page)).toHaveCount(0);
  await page.evaluate(() => window.fixture.pending.send_server_command_cmd[0].resolve());
  await expect(button(page, 'Отправить')).toBeEnabled(); await expect(input).toHaveValue('//wand');
  await input.press('Enter');
  expect((await sent(page)).at(-1)).toEqual({ serverId: 1, command: '//wand' });
  await page.evaluate(() => window.fixture.pending.send_server_command_cmd[1].reject('stdin недоступен'));
  await expect(page.getByText('stdin недоступен', { exact: true })).toBeVisible();
  await expect(input).toHaveValue('//wand'); await expect(button(page, 'Отправить')).toBeEnabled();
});

test('compact popup stays reachable and editing a middle token preserves the rest of the command', async ({ page }) => {
  await page.setViewportSize({ width: 640, height: 427 });
  await openRunningConsole(page);
  const input = commandInput(page), list = options(page);
  await input.fill('/');
  await input.scrollIntoViewIfNeeded();
  await expect(list.getByRole('option', { selected: true })).toBeInViewport({ ratio: 1 });
  await input.press('ArrowUp'); // wrap and scroll a long list to its last entry
  await expect(list.getByRole('option', { selected: true })).toContainText('stop');
  await expect(list.getByRole('option', { selected: true })).toBeInViewport({ ratio: 1 });
  await expect(input).toBeInViewport({ ratio: 1 });
  await list.getByRole('option', { name: /^gamerule/ }).click();
  await expect(input).toHaveValue('/gamerule ');
  await expect(list.getByRole('option', { selected: true })).toContainText('keepInventory');
  await expect(list.getByRole('option', { selected: true })).toBeInViewport({ ratio: 1 });
  await input.fill('/gaxxx creative Steve');
  await input.press('Home');
  for (let n = 0; n < 3; n++) await input.press('ArrowRight');
  await expect(list.locator('code')).toHaveText(['gamemode', 'gamerule']);
  await input.press('Tab'); await expect(input).toHaveValue('/gamemode creative Steve');
  expect(await sent(page)).toEqual([]);
});
