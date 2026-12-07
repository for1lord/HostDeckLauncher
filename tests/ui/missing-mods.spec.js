import { openCatalogControls, test, expect, start, nav, button, calls, tickServers } from './helpers.js';
import { missingMods } from '../../src/lib/missingMods.ts';

const create = "\t - Mod 'Create Questing' (create_questing) 1.0.0 requires any version of ftbquests, which is missing!";
const vaaz = "\t - Mod 'Vaaz Trader Info' (vaaztraderinfo) 1.0.0 requires any version of prominentbase, which is missing!";
const log = [
  '[09:01:40] [main/WARN]: Mod resolution failed',
  '[09:01:41] [main/ERROR]: Incompatible mods found!',
  'A potential solution has been determined, this may resolve your problem:',
  '\t - Install ftbquests, any version.', '\t - Install prominentbase, any version.', 'More details:', create, vaaz,
].join('\n');
const serverName = 'Prominence II: Hasturian Era';
const help = page => page.getByRole('region', { name: 'Недостающие моды' });
const row = (page, id) => help(page).getByRole('listitem').filter({ has: button(page, `Найти ${id} в каталоге`) });
const selectS2 = async page => { await page.locator('.side-item').filter({ hasText: serverName }).click(); };
async function setup(page) {
  await page.addInitScript(({ log, serverName }) => { window.configureFixture = f => {
    Object.assign(f.boot.servers[1], { name: serverName, core: 'fabric', mcVersion: '1.20.1' });
    f.handlers.get_server_logs_cmd = ({ serverId }) => serverId === 2 ? log : '[main/WARN]: Optional mod not found';
    f.handlers.begin_dropped_file = ({ name }) => name;
    f.handlers.append_dropped_file = () => null;
    f.defaults.discard_dropped_file = null;
    f.handlers.search_catalog = ({ projectType }) => ({ totalHits: 2, hits: [
      { ...f.hit('Other project', projectType), projectId: 'A123' }, { ...f.hit('Actual project', projectType), projectId: 'Chosen42' },
    ] });
    f.handlers.install_dropped_file = () => { throw Error('unexpected global file import'); };
    f.hold('install_repair_jar');
    f.hold('install_catalog_item');
  }; }, { log, serverName });
  await start(page); await nav(page, /^Серверы/); await selectS2(page); await button(page, 'Консоль и краши').click();
}
async function dropFile(locator, ...names) {
  return locator.evaluate((node, names) => {
    const dataTransfer = new DataTransfer();
    for (const name of names) dataTransfer.items.add(new File(['example'], name));
    for (const type of ['dragenter', 'dragover', 'drop']) {
      node.dispatchEvent(new DragEvent(type, { dataTransfer, bubbles: true, cancelable: true }));
    }
  }, names);
}

test('explicit dependency records only, deduplicated by provided ID with all requiring mods and ranges', () => {
  const forge = "\tMod ID: 'required_lib', Requested by: 'example', Expected range: '[1.0,2.0)', Actual version: '[MISSING]'";
  const lines = [log, create, forge, forge,
    "- Mod 'Another Mod' (second) 2.0 requires version 4 or later of ftbquests, which is missing!",
    create.replace('requires', 'recommends'), create.replace('ftbquests', 'java'),
    create.replace('which is missing!', 'but only the wrong version is present: 1.0!'),
    forge.replace('[MISSING]', '0.9'), '[INFO] <Player> ' + create, 'ClassNotFoundException: lib.Missing',
    'Fix: add [add:maybe 1], remove [], replace []', 'HARD_DEP conflicting_mod 2 {depends outdated @ [>1]}',
  ];
  expect(missingMods(lines.join('\r\n'))).toEqual([
    { id: 'ftbquests', reasons: ['Create Questing · любая версия', 'Another Mod · версия 4 или новее'] },
    { id: 'prominentbase', reasons: ['Vaaz Trader Info · любая версия'] },
    { id: 'required_lib', reasons: ['example · [1.0,2.0)'] },
  ]);
});

test('S2 console explains its two errors without analysis, ignores filters, updates live, clears on a new run', async ({ page }) => {
  await setup(page);
  await expect(help(page).getByRole('listitem')).toHaveCount(2);
  await expect(row(page, 'ftbquests')).toContainText('Create Questing');
  await expect(row(page, 'prominentbase')).toContainText('Vaaz Trader Info');
  await expect(help(page)).toContainText(`S2 · ${serverName}`);
  await button(page, 'Ошибки / Warn').click();
  await expect(row(page, 'ftbquests')).toBeVisible();
  await expect(page.locator('.console-body')).not.toContainText('Create Questing');
  expect(await calls(page, 'analyze_logs_cmd')).toEqual([]);
  expect(await calls(page, 'search_catalog')).toEqual([]);
  await page.locator('.side-item').filter({ hasText: 'SMP Companion' }).click();
  await expect(help(page)).toHaveCount(0);
  await selectS2(page);
  await page.evaluate(() => window.fixture.emit('server-log-reset', 2));
  await expect(help(page)).toHaveCount(0);
  await page.evaluate(line => window.fixture.emit('server-log', { id: 2, line }), vaaz);
  await expect(help(page).getByRole('listitem')).toHaveCount(1);
  await expect(row(page, 'prominentbase')).toBeVisible();
  await button(page, 'Очистить').click(); await expect(help(page)).toHaveCount(0);
});

test('local JAR and file picker share the queue but never the pack/pending-client destination, even after switching servers', async ({ page }) => {
  await setup(page);
  // No archive/pending dispatch in the repair panel, including on its search target.
  await dropFile(row(page, 'ftbquests'), 'not-a-mod.zip');
  await dropFile(help(page).getByRole('group', { name: /^Подбор в каталоге/ }), 'manual.jar');
  expect(await calls(page, 'begin_dropped_file')).toEqual([]);
  await dropFile(row(page, 'ftbquests'), 'Misleading.jar');
  await page.getByLabel('Файл .jar для prominentbase').setInputFiles({ name: 'Pack-Library.jar', mimeType: 'application/java-archive', buffer: Buffer.from('example') });
  await expect.poll(async () => (await calls(page, 'install_repair_jar')).length).toBe(1);
  await page.locator('.side-item').filter({ hasText: 'SMP Companion' }).click();
  await page.evaluate(() => window.fixture.pending.install_repair_jar[0].reject('В манифесте нет ID ftbquests. Файл не установлен.'));
  await expect(page.locator('.toast-wrap')).toContainText('В манифесте нет ID ftbquests');
  await expect.poll(async () => (await calls(page, 'install_repair_jar')).length).toBe(2);
  expect(await calls(page, 'install_repair_jar')).toEqual([
    { token: 'Misleading.jar', serverId: 2, loader: 'fabric', mcVersion: '1.20.1', requiredId: 'ftbquests' },
    { token: 'Pack-Library.jar', serverId: 2, loader: 'fabric', mcVersion: '1.20.1', requiredId: 'prominentbase' },
  ]);
  await page.evaluate(() => window.fixture.pending.install_repair_jar[1].resolve('Pack-Library.jar'));
  await expect.poll(async () => (await calls(page, 'discard_dropped_file')).length).toBe(2);
  expect(await calls(page, 'install_dropped_file')).toEqual([]);
  expect(await calls(page, 'install_modpack_from_catalog')).toEqual([]);
  await expect(page.locator('.side-item.active')).toContainText('SMP Companion');
  await nav(page, 'Каталог'); await expect(page.getByRole('region', { name: 'Загрузки' })).toContainText(`S2 · ${serverName}`);
});

test('dragging a hint opens a pinned compatible search; only the project/version the user selects is enqueued', async ({ page }) => {
  await setup(page);
  await row(page, 'ftbquests').dragTo(help(page).getByRole('group', { name: /^Подбор в каталоге/ }));
  await expect(page.getByRole('searchbox')).toHaveValue('ftbquests');
  await openCatalogControls(page);
  await expect(page.getByLabel('Версия Minecraft')).toHaveAttribute('data-value', '1.20.1');
  await expect(page.getByLabel('Загрузчик')).toBeDisabled();
  await expect(button(page, 'В клиент')).toHaveCount(0);
  await expect(button(page, 'Сборки')).toHaveCount(0);
  expect(await calls(page, 'install_catalog_item')).toEqual([]);
  const searches = await calls(page, 'search_catalog');
  expect(searches.length).toBeGreaterThan(0);
  for (const search of searches) expect(search).toMatchObject({ query: 'ftbquests', projectType: 'mod', loader: 'fabric', mcVersion: '1.20.1', serverOnly: true });
  await page.getByRole('searchbox').fill('FTB Quests'); await page.getByRole('searchbox').press('Enter');
  await button(page.locator('.mod-card').filter({ hasText: 'Actual project' }), 'Версии').click();
  await button(page.getByRole('dialog'), 'Выбрать').click();
  expect((await calls(page, 'install_catalog_item'))[0]).toMatchObject({ targetKind: 'server', targetId: '2',
    source: 'modrinth', projectId: 'Chosen42', projectType: 'mod', versionId: 'v-Chosen42', loader: 'fabric', mcVersion: '1.20.1', repairFor: 'ftbquests' });
  await button(page, 'Вернуться в консоль').click(); await expect(help(page)).toContainText('S2');
  await page.evaluate(() => window.fixture.pending.install_catalog_item[0].resolve({ installedFiles: ['FTB-Quests.jar'], skippedWarnings: [] }));
  await nav(page, 'Каталог'); await expect(button(page, 'В клиент')).toBeVisible();
  await expect(page.getByRole('searchbox')).toHaveValue('');
});

test('a running, reconfigured or deleted server cannot redirect a hint to the active profile or first server', async ({ page }) => {
  await setup(page);
  await page.evaluate(() => { window.fixture.boot.servers[1].status = 'running'; }); await tickServers(page);
  await expect(page.getByLabel('Файл .jar для ftbquests')).toBeDisabled();
  await dropFile(row(page, 'ftbquests'), 'manual.jar');
  expect(await calls(page, 'begin_dropped_file')).toEqual([]);
  await button(help(page), 'Найти ftbquests в каталоге').click();
  const install = button(page.locator('.mod-card').first(), 'Установить');
  await expect(install).toBeDisabled();
  await page.evaluate(() => { Object.assign(window.fixture.boot.servers[1], { status: 'stopped', mcVersion: '1.21.4' }); }); await tickServers(page);
  await expect(page.locator('.catalog-layout > aside')).toContainText('изменились'); await expect(install).toBeDisabled();
  await page.evaluate(() => window.fixture.boot.servers.pop()); await tickServers(page);
  await expect(page.locator('.catalog-layout > aside')).toContainText('Сервер из подсказки удалён'); await expect(install).toBeDisabled();
  expect(await calls(page, 'install_catalog_item')).toEqual([]);
  expect(await calls(page, 'install_dropped_file')).toEqual([]);
});

test('on a short console the raw log and command line remain reachable, without dismissing diagnostics', async ({ page }) => {
  await page.setViewportSize({ width: 960, height: 580 }); await setup(page);
  const console = page.locator('.console-full-card');
  await expect(console).toHaveCSS('overflow-y', 'auto');
  expect((await page.locator('.console-body').boundingBox()).height).toBeGreaterThanOrEqual(100);
  const command = page.getByRole('combobox', { name: 'Команда сервера' });
  await command.scrollIntoViewIfNeeded(); await expect(command).toBeInViewport();
  await help(page).locator('summary').click(); await expect(row(page, 'ftbquests')).toBeHidden();
  await help(page).locator('summary').click(); await expect(row(page, 'ftbquests')).toBeVisible();
});

test('the repair rows own local drops, but a subsequent archive dropped elsewhere in the console still imports a pack', async ({ page }) => {
  await setup(page);
  const over = async locator => locator.evaluate(node => {
    const dataTransfer = new DataTransfer(); dataTransfer.items.add(new File(['file'], 'mod.jar'));
    node.dispatchEvent(new DragEvent('dragover', { bubbles: true, cancelable: true, dataTransfer }));
  });
  const overlay = page.getByText('Отпустите сборку для импорта');
  await over(page.locator('.console-body')); await expect(overlay).toBeVisible();
  await over(row(page, 'ftbquests')); await expect(overlay).toHaveCount(0);
  await dropFile(row(page, 'ftbquests'), 'one.jar', 'two.jar');
  expect(await calls(page, 'begin_dropped_file')).toEqual([]);
  await page.evaluate(() => {
    const f = window.fixture;
    f.handlers.install_dropped_file = () => ({ kind: 'pack', result: { instance: { ...f.boot.instances[0], id: 'new-pack', name: 'New pack' }, downloadedFiles: 0, skippedWarnings: [] } });
  });
  await dropFile(page.locator('.console-body'), 'new.mrpack');
  await button(page.getByRole('dialog'), 'Профиль одиночной игры').click();
  await expect(page.locator('.side-item.active')).toContainText('New pack');
  expect((await calls(page, 'install_dropped_file')).map(c => c.token)).toEqual(['new.mrpack']);
  expect(await calls(page, 'install_repair_jar')).toEqual([]);
});
