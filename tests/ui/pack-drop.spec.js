import { catalogNav, openCatalogControls, openCatalogMenu, catalogChoice, test, expect, start, nav, button, calls } from './helpers.js';

const drop = (page, { files = [], links = '', format = 'text/uri-list' }) => page.evaluate(({ files, links, format }) => {
  const dataTransfer = new DataTransfer();
  for (const [name, size] of files) dataTransfer.items.add(new File([new Uint8Array(size)], name, { lastModified: 1 }));
  if (links) dataTransfer.setData(format, links);
  const event = new DragEvent('drop', { dataTransfer, bubbles: true, cancelable: true });
  document.body.dispatchEvent(event);
  return event.defaultPrevented;
}, { files, links, format });

const choice = page => page.getByRole('dialog', { name: 'Что создать из сборки?' });
const profile = page => button(choice(page), 'Профиль одиночной игры').click();
const server = page => button(choice(page), 'Новый сервер').click();
const downloads = page => page.getByRole('region', { name: 'Загрузки' });

test('external file drop on any tab imports archives without a selected profile, one at a time and in bounded chunks', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = f => {
    const instance = f.boot.instances[0]; f.boot.instances = [];
    let name = ''; window.chunks = [];
    f.handlers.begin_dropped_file = args => (name = args.name);
    f.handlers.append_dropped_file = chunk => { window.chunks.push(chunk.byteLength); };
    f.defaults.discard_dropped_file = null;
    f.handlers.install_dropped_file = () => ({ kind: 'pack', result: { instance: { ...instance, id: name, name }, downloadedFiles: 4, skippedWarnings: [] } });
  }; });
  await start(page); await nav(page, 'Миры');
  await page.evaluate(() => {
    const dataTransfer = new DataTransfer(); dataTransfer.items.add(new File(['x'], 'A.mrpack'));
    document.body.dispatchEvent(new DragEvent('dragenter', { bubbles: true, cancelable: true, dataTransfer }));
  });
  await expect(page.getByText('Отпустите сборку для импорта')).toBeVisible();
  expect(await drop(page, { files: [['Pack.MRPACK', 1048580], ['Other.ZIP', 2]] })).toBe(true);
  await expect(page.getByText('Отпустите сборку для импорта')).toHaveCount(0);
  expect(await calls(page, 'begin_dropped_file')).toEqual([]);
  await profile(page);
  await expect(page.locator('.side-item.active')).toContainText('Other.ZIP');
  expect(await page.evaluate(() => window.chunks)).toEqual([1048576, 4, 2]);
  expect((await calls(page, 'install_dropped_file')).map(c => [c.token, c.instanceId])).toEqual([
    ['Pack.MRPACK', null], ['Other.ZIP', null],
  ]);
  expect(await calls(page, 'discard_dropped_file')).toEqual([{ token: 'Pack.MRPACK' }, { token: 'Other.ZIP' }]);
  expect(await calls(page, 'pick_import_archive')).toEqual([]);
});

test('a failed file does not block a pending CurseForge drop; its target stays pinned across profile switches', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = f => {
    f.hold('install_catalog_item');
    let uploading = '';
    f.handlers.begin_dropped_file = ({ name }) => (uploading = name);
    f.handlers.append_dropped_file = () => { if (uploading === 'broken.zip') throw Error('read interrupted'); };
    f.defaults.discard_dropped_file = null;
    f.handlers.install_dropped_file = () => ({ kind: 'pending', result: { collected: 1, remaining: [] } });
  }; });
  await start(page); await catalogNav(page); await button(page.locator('.mod-card').first(), 'Установить').click();
  await drop(page, { files: [['broken.zip', 2], ['cancelled.zip', 2], ['manual.jar', 3]] });
  await profile(page);
  await button(downloads(page), 'Убрать из очереди: cancelled.zip').click();
  expect(await calls(page, 'begin_dropped_file')).toHaveLength(0);
  await nav(page, 'Профили'); await page.locator('.side-item').filter({ hasText: 'Forge QA' }).click();
  await page.evaluate(() => window.fixture.pending.install_catalog_item[0].resolve({ installedFiles: ['1.jar'], skippedWarnings: [] }));
  await expect.poll(async () => (await calls(page, 'discard_dropped_file')).length).toBe(2);
  expect((await calls(page, 'install_dropped_file')).map(c => [c.token, c.instanceId])).toEqual([['manual.jar', 'fabric-smp-1']]);
  await catalogNav(page); await expect(downloads(page)).toContainText('read interrupted');
  await expect(downloads(page)).toContainText('В профиль «Fabric SMP 1.21.4» перенесено файлов: 1');
});

test('provider page/version and Modrinth archive links queue by identifiers; other links never navigate or download', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = f => {
    f.hold('install_modpack_from_catalog');
    f.handlers.resolve_pack_link = ({ source, project, version }) => ({ projectId: source === 'curseforge' ? '42' : project, versionId: version });
  }; });
  await start(page); await catalogNav(page);
  for (const link of ['https://example.org/path/pack.zip', 'https://modrinth.com/mod/sodium', 'https://www.curseforge.com/minecraft/mc-mods/other']) {
    expect(await drop(page, { links: link })).toBe(true);
  }
  expect(await calls(page, 'resolve_pack_link')).toEqual([]);
  await drop(page, { links: '# pack\r\nhttps://modrinth.com/modpack/my-pack?ref=share\r\nhttps://www.curseforge.com/minecraft/modpacks/cf-pack/files/51' });
  await drop(page, { links: 'https://cdn.modrinth.com/data/Ab123/versions/Ver456/Pack%201.mrpack', format: 'text/plain' });
  await profile(page); await profile(page);
  await expect(downloads(page).locator('[data-state="queued"]')).toHaveCount(2);
  expect(await calls(page, 'resolve_pack_link')).toEqual([{ source: 'modrinth', project: 'my-pack', version: null, byId: false }]);
  for (const index of [0, 1]) {
    await page.evaluate(i => window.fixture.pending.install_modpack_from_catalog[i].reject('CDN offline'), index);
    await expect.poll(async () => (await calls(page, 'install_modpack_from_catalog')).length).toBe(index + 2);
  }
  expect((await calls(page, 'resolve_pack_link')).slice(1)).toEqual([
    { source: 'curseforge', project: 'cf-pack', version: '51', byId: false }, { source: 'modrinth', project: 'Ab123', version: 'Ver456', byId: true },
  ]);
  expect((await calls(page, 'install_modpack_from_catalog')).map(c => [c.source, c.projectId, c.versionId])).toEqual([
    ['modrinth', 'my-pack', null], ['curseforge', '42', '51'], ['modrinth', 'Ab123', 'Ver456'],
  ]);
  expect(await calls(page, 'open_external_target')).toEqual([]);
  expect(await page.url()).toContain('/tests/ui/launcher.html');
});

test('browser-dragged project and version pages keep the requested provider version; a non-pack resolution fails closed', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = f => {
    f.handlers.resolve_pack_link = ({ project, version }) => {
      if (project === '42') throw Error('По ссылке находится не сборка');
      return { projectId: project === 'cf-pack' ? '43' : 'M123', versionId: version ? 'V456' : null };
    };
    f.handlers.install_modpack_from_catalog = ({ projectId }) => ({ instance: { ...f.boot.instances[0], id: `imported-${projectId}` }, downloadedFiles: 1, skippedWarnings: [] });
  }; });
  await start(page); await catalogNav(page);
  await drop(page, { links: 'https://www.curseforge.com/projects/42\nhttps://modrinth.com/modpack/my.pack/version/1.0%2B2\nhttps://www.curseforge.com/minecraft/modpacks/cf-pack/' });
  await profile(page);
  await expect.poll(async () => (await calls(page, 'resolve_pack_link')).length).toBe(3);
  expect(await calls(page, 'resolve_pack_link')).toEqual([
    { source: 'curseforge', project: '42', version: null, byId: true },
    { source: 'modrinth', project: 'my.pack', version: '1.0+2', byId: false },
    { source: 'curseforge', project: 'cf-pack', version: null, byId: false },
  ]);
  expect((await calls(page, 'install_modpack_from_catalog')).map(c => [c.projectId,c.versionId])).toEqual([['M123','V456'], ['43', null]]);
});

test('archive picker shares the queue; changing profile while waiting is not undone by a completed import', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = f => {
    f.hold('install_catalog_item'); f.defaults.pick_import_archive = 'C:\\Downloads\\picked.zip';
    f.handlers.import_modpack_cmd = () => ({ instance: { ...f.boot.instances[0], id: 'pack', name: 'Picked' }, downloadedFiles: 0, skippedWarnings: [] });
  }; });
  await start(page); await catalogNav(page); await button(page.locator('.mod-card').first(), 'Установить').click();
  await nav(page, 'Профили'); await button(page, 'Импорт сборки').click();
  await page.locator('.side-item').filter({ hasText: 'Forge QA' }).click();
  expect(await calls(page, 'import_modpack_cmd')).toEqual([]);
  await page.evaluate(() => window.fixture.pending.install_catalog_item[0].reject('offline'));
  await expect(page.locator('.sidebar')).toContainText('Picked');
  await expect(page.locator('.side-item.active')).toContainText('Forge QA');
  expect((await calls(page, 'import_modpack_cmd'))[0]).toMatchObject({ archivePath: 'C:\\Downloads\\picked.zip', customName: null });
});

test('a dropped page and a catalog click for the same pack do not schedule two new profiles', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = f => {
    f.handlers.search_catalog = () => ({ totalHits: 1, hits: [{ ...f.hit('Pack name', 'modpack'), projectId: 'Ab123', slug: 'my-pack' }] });
    f.hold('install_modpack_from_catalog');
  }; });
  await start(page); await catalogNav(page); await catalogChoice(page, 'Сборки');
  await button(page, 'Скачать сборку').click();
  await drop(page, { links: 'https://modrinth.com/modpack/my-pack/' });
  await profile(page);
  await expect(page.locator('.toast-wrap')).toContainText('Уже в очереди');
  await expect(downloads(page).getByRole('listitem')).toHaveCount(1);
  expect(await calls(page, 'resolve_pack_link')).toEqual([]);
});

const packName = 'Prominence_II_Hasturian_Era_Server_Pack_v3.9.6.zip';
const setupDialog = page => page.getByRole('dialog', { name: 'Параметры серверной сборки' });
async function serverFixture(page) {
  await page.addInitScript(() => { window.configureFixture = f => {
    f.handlers.begin_dropped_file = ({ name }) => name;
    f.defaults.append_dropped_file = f.defaults.discard_dropped_file = f.defaults.discard_server_pack = null;
    f.handlers.prepare_dropped_server_pack = ({ token }) => ({ token: 'staged', name: token.replace(/\.zip$/i, ''), files: 410, mcVersion: null, core: null, loaderVersion: null });
    f.handlers.prepare_catalog_server_pack = () => ({ token: 'from-link', name: 'Server 3.9.6', files: 410, mcVersion: '1.20.1', core: 'fabric', loaderVersion: '0.16.10' });
    f.handlers.create_server_from_pack = ({ versions }) => ({ ...f.boot.servers[0], ...versions, id: 3, name: 'Server 3.9.6', status: 'stopped' });
  }; });
  await start(page);
}

test('a plain CurseForge Server Pack goes to a new standalone server, not S2 or a client profile', async ({ page }) => {
  await serverFixture(page); await nav(page, 'Серверы'); await page.locator('.side-item').filter({ hasText: 'Paper QA' }).click();
  await drop(page, { files: [[packName, 1048577]] });
  await expect(choice(page)).toContainText(packName);
  expect(await calls(page, 'begin_dropped_file')).toEqual([]);
  await server(page);
  await expect(setupDialog(page)).toBeVisible();
  expect(await calls(page, 'create_server_from_pack')).toEqual([]);
  const create = button(setupDialog(page), 'Создать сервер');
  await expect(create).toBeDisabled();
  await setupDialog(page).getByLabel('Версия Minecraft').fill('1.20.1');
  await expect(create).toBeDisabled();
  await setupDialog(page).getByRole('combobox').selectOption('fabric');
  await setupDialog(page).getByLabel('Версия загрузчика').fill('0.16.10');
  await create.click();
  await expect(page.locator('.side-item.active')).toContainText('Server 3.9.6');
  await expect(page.locator('.sidebar')).toContainText('Paper QA');
  expect(await calls(page, 'create_server_from_pack')).toEqual([{ token: 'staged', versions: { core: 'fabric', mcVersion: '1.20.1', loaderVersion: '0.16.10' } }]);
  for (const cmd of ['install_dropped_file', 'import_modpack_cmd', 'sync_companion_server_cmd', 'install_server_core_cmd', 'start_server_cmd']) expect(await calls(page, cmd)).toEqual([]);
  await catalogNav(page); await expect(downloads(page)).toContainText('Создан сервер S3');
});

test('Escape cancels before uploading; cancelling incomplete server setup discards the staging token and unblocks the FIFO', async ({ page }) => {
  await serverFixture(page); await catalogNav(page);
  await drop(page, { files: [[packName, 2]] }); await expect(choice(page)).toBeVisible(); await page.keyboard.press('Escape');
  await expect(choice(page)).toHaveCount(0); expect(await calls(page, 'begin_dropped_file')).toEqual([]);
  await drop(page, { files: [[packName, 2]] }); await server(page);
  await expect(setupDialog(page)).toBeVisible();
  await button(setupDialog(page), 'Отмена').click();
  await expect.poll(() => calls(page, 'discard_server_pack')).toEqual([{ token: 'staged' }]);
  expect(await calls(page, 'create_server_from_pack')).toEqual([]);
  await expect(downloads(page).getByRole('listitem')).toHaveCount(0);
  await drop(page, { links: 'https://www.curseforge.com/minecraft/modpacks/prominence-2-hasturian-era/files/7221001' }); await server(page);
  await expect(page.locator('.side-item.active')).toContainText('Server 3.9.6');
  expect((await calls(page, 'prepare_catalog_server_pack'))[0]).toMatchObject({ project: 'prominence-2-hasturian-era', source: 'curseforge', version: '7221001', byId: false });
  expect(await calls(page, 'create_server_from_pack')).toEqual([{ token: 'from-link', versions: { core: 'fabric', mcVersion: '1.20.1', loaderVersion: '0.16.10' } }]);
  expect(await calls(page, 'install_modpack_from_catalog')).toEqual([]);
});

test('invalid server ZIP stays an error: it cannot silently create a profile or an empty server', async ({ page }) => {
  await serverFixture(page); await catalogNav(page);
  await page.evaluate(() => { window.fixture.handlers.prepare_dropped_server_pack = () => { throw Error('Нет готовых серверных модов'); }; });
  await drop(page, { files: [['scripts-only.zip', 10]] }); await server(page);
  await expect(downloads(page).locator('[data-state="error"]')).toContainText('Нет готовых серверных модов');
  expect(await calls(page, 'create_server_from_pack')).toEqual([]);
  expect(await calls(page, 'install_dropped_file')).toEqual([]);
});

test('a known pending CurseForge resource ZIP is still delivered to the selected profile without a pack choice', async ({ page }) => {
  await serverFixture(page); await catalogNav(page);
  await page.evaluate(() => {
    const f = window.fixture; f.defaults.get_pending_cf_files = [{ fileName: 'Resource.zip' }];
    f.defaults.install_dropped_file = { kind: 'pending', result: { collected: 1, remaining: [] } };
  });
  await drop(page, { files: [['Resource.zip', 8]] });
  await expect(downloads(page)).toContainText('перенесено файлов: 1');
  await expect(choice(page)).toHaveCount(0);
  expect((await calls(page, 'install_dropped_file'))[0]).toMatchObject({ token: 'Resource.zip', instanceId: 'fabric-smp-1', pendingOnly: true });
});

test('long task queue scrolls inside a small window and allows removing the last waiting download', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = f => f.hold('install_catalog_item'); });
  await start(page); await catalogNav(page);
  await button(page.locator('.mod-card').first(), 'Установить').click();
  await drop(page, { files: Array.from({ length: 8 }, (_, i) => [i + '.zip', 2]) });
  await profile(page);
  await page.setViewportSize({ width: 640, height: 427 });
  await page.locator('.task-pill').click();
  const pop = page.locator('.task-pop');
  await expect(pop).toBeInViewport({ ratio: 1 });
  expect(await pop.evaluate(el => el.scrollHeight > el.clientHeight)).toBe(true);
  const last = button(pop, 'Убрать из очереди: 7.zip');
  await last.click();
  await expect(last).toHaveCount(0);
  await button(pop, 'Открыть каталог').click();
  await expect(pop).toHaveCount(0);
  await expect(downloads(page).locator('[data-state="queued"]')).toHaveCount(7);
});
