import { openCatalogControls, openCatalogMenu, test, expect, button, nav, start, calls, tickServers } from './helpers.js';

const pack = 'Prominence_II_Hasturian_Era_Server_Pack_v3.9.6';
const filesTab = (page) => button(page, 'Моды и плагины');
const panel = (page) => page.getByRole('region', { name: 'Файлы сервера' });
const serverReads = async (page) => (await calls(page, 'list_installed_content_cmd')).filter(c => c.targetKind === 'server');
const target = (targetId, projectType) => ({ targetKind: 'server', targetId, projectType });

async function openPackServer(page) {
  await page.addInitScript((name) => { window.configureFixture = f => {
    Object.assign(f.boot.servers[1], { id: 3, name, core: 'paper', mcVersion: '1.20.1', port: 25566, status: 'running', linkedInstanceId: null });
    f.handlers.inspect_server_core_cmd = ({ serverId }) => serverId === 3
      ? { state: 'detected', core: { name: 'paper', mcVersion: '1.20.1', loaderVersion: null } } : { state: 'unknown' };
  }; }, pack);
  await start(page); await nav(page, /^Серверы/);
  await button(page.locator('.sidebar'), `${pack} (S3)`).click();
}

test('an online Paper pack can show mods on disk even with zero plugins, without changing its core', async ({ page }) => {
  await openPackServer(page);
  await page.evaluate(() => {
    const f = window.fixture;
    f.modFiles = [{ file: 'pack-mod.jar', enabled: true, sizeBytes: 5120 }, { file: 'other.jar.disabled', enabled: false, sizeBytes: 1024 }];
    f.handlers.list_installed_content_cmd = ({ targetKind, targetId, projectType }) =>
      targetKind === 'server' && targetId === '3' && projectType === 'mod' ? f.modFiles : [];
  });
  expect(await serverReads(page)).toEqual([]); // no JAR hashing on the Overview tab
  await filesTab(page).click();
  const files = panel(page), catalog = button(files, 'Из каталога');
  await expect(button(files, 'Плагины')).toHaveAttribute('aria-pressed', 'true');
  await expect(files).toContainText('servers/3/plugins/ · Файлов на диске: 0');
  await expect(catalog).toBeEnabled();
  await button(files, 'Моды').click();
  await expect(files).toContainText('servers/3/mods/ · Файлов на диске: 2');
  await expect(files.getByRole('listitem')).toHaveCount(2);
  await expect(files.getByRole('listitem').last()).toContainText('other.jar.disabled');
  await expect(files).toContainText('Paper не загружает моды из mods/');
  await expect(catalog).toBeDisabled();
  await button(page, 'Бэкапы').click();
  await expect(page.getByRole('heading', { name: /^ZIP-бэкапы сервера/ })).toBeVisible();
  await filesTab(page).click();
  await button(files, 'Моды').click();
  await expect(files.getByRole('listitem').first()).toContainText('pack-mod.jar');
  const readsBeforeTick = await serverReads(page);
  await tickServers(page);
  expect(await serverReads(page)).toEqual(readsBeforeTick);
  await expect(files.getByRole('listitem').first()).toContainText('pack-mod.jar');
  await page.evaluate(() => window.fixture.modFiles.push({ file: 'added.jar', enabled: true, sizeBytes: 2048 }));
  await button(files, 'Обновить').click();
  await expect(files).toContainText('servers/3/mods/ · Файлов на диске: 3');
  await expect(files.getByRole('listitem').last()).toContainText('added.jar');
  for (const cmd of ['install_server_core_cmd', 'stop_server_cmd', 'start_server_cmd', 'install_catalog_item']) {
    expect(await calls(page, cmd)).toHaveLength(0);
  }
});

test('file actions use the visible folder on the selected server even when names coincide', async ({ page }) => {
  await openPackServer(page);
  await page.evaluate(() => {
    const f = window.fixture;
    f.boot.servers[1].status = 'stopped';
    const jar = title => ({ file: 'shared.jar', title, enabled: true, sizeBytes: 1024 });
    const disk = { 1: { mod: [jar('S1 mod')], plugin: [] }, 3: { mod: [jar('S3 mod')], plugin: [jar('S3 plugin')] } };
    f.handlers.list_installed_content_cmd = ({ targetId, projectType }) => disk[targetId][projectType];
    f.handlers.toggle_content_cmd = ({ targetId, projectType, file }) => {
      const row = disk[targetId][projectType].find(r => r.file === file);
      row.enabled = false; row.file += '.disabled'; return false;
    };
    f.handlers.delete_content_cmd = ({ targetId, projectType, file }) => {
      disk[targetId][projectType] = disk[targetId][projectType].filter(r => r.file !== file);
    };
  });
  await tickServers(page); await filesTab(page).click();
  const files = panel(page), row = files.getByRole('listitem');
  await expect(row).toContainText('S3 plugin');
  await button(row, 'Выкл').click();
  await expect(row).toContainText('shared.jar.disabled');
  expect(await calls(page, 'toggle_content_cmd')).toEqual([{ ...target('3', 'plugin'), file: 'shared.jar' }]);
  await button(files, 'Моды').click();
  await expect(row).toContainText('S3 mod');
  await button(row, 'Удалить').click();
  await expect(files).toContainText('В mods/ файлы не найдены');
  expect(await calls(page, 'delete_content_cmd')).toEqual([{ ...target('3', 'mod'), file: 'shared.jar' }]);
  await button(files, 'Плагины').click();
  await expect(row).toContainText('shared.jar.disabled');
  await page.locator('.side-item').first().click();
  await expect(button(files, 'Моды')).toHaveAttribute('aria-pressed', 'true');
  await expect(row).toContainText('S1 mod');
  await button(files, 'Из каталога').click();
  await openCatalogControls(page);
  await expect(page.getByLabel('Профиль или сервер для установки')).toHaveValue('1');
  await expect(page.getByLabel('Загрузчик', { exact: true })).toHaveAttribute('data-value', 'fabric');
  await openCatalogMenu(page, 'Источник и тип контента');
  await expect(button(page, 'Моды')).toHaveAttribute('aria-pressed', 'true');
});

test('late reads never replace another folder or server, and a failed read can be retried', async ({ page }) => {
  await openPackServer(page);
  await page.evaluate(() => window.fixture.hold('list_installed_content_cmd'));
  await filesTab(page).click();
  const files = panel(page), refresh = button(files, 'Обновить');
  await expect(files.getByRole('status')).toContainText('Чтение файлов');
  await expect(files).not.toContainText('Файлов на диске: 0');
  await button(files, 'Моды').click();
  await expect.poll(() => serverReads(page)).toEqual([target('3', 'plugin'), target('3', 'mod')]);
  await page.evaluate(() => window.fixture.pending.list_installed_content_cmd[1].resolve([{ file: 'paper-pack.jar', enabled: true, sizeBytes: 500 }]));
  await expect(files.getByRole('listitem')).toContainText('paper-pack.jar');
  await page.evaluate(() => window.fixture.pending.list_installed_content_cmd[0].reject('old plugin error'));
  await expect(files.getByRole('alert')).toHaveCount(0);
  await refresh.click(); // delayed S3 mods scan
  await page.locator('.side-item').first().click();
  await expect.poll(() => serverReads(page)).toEqual([target('3', 'plugin'), target('3', 'mod'), target('3', 'mod'), target('1', 'mod')]);
  await page.evaluate(() => window.fixture.pending.list_installed_content_cmd[3].reject('read failed'));
  await expect(files.getByRole('alert')).toContainText('Не удалось прочитать mods/: read failed');
  await page.evaluate(() => window.fixture.pending.list_installed_content_cmd[2].resolve([{ file: 'wrong-server.jar', enabled: true, sizeBytes: 123 }]));
  await expect(files.getByRole('listitem')).toHaveCount(0);
  await refresh.click();
  await expect.poll(async () => (await serverReads(page)).length).toBe(5);
  await page.evaluate(() => window.fixture.pending.list_installed_content_cmd[4].resolve([{ file: 's1.jar', enabled: true, sizeBytes: 456 }]));
  await expect(files.getByRole('listitem')).toContainText('s1.jar');
  await expect(files).toContainText('servers/1/mods/ · Файлов на диске: 1');
});

test('long invitation title and refresh label fit inside their own card at desktop and compact scales', async ({ page }) => {
  await openPackServer(page); await button(page, 'Сеть и туннели').click();
  const title = page.getByRole('heading', { name: /^Приглашение на/ });
  const card = page.locator('.card').filter({ has: title });
  const refresh = button(card, 'Обновить сеть');
  await expect(title).toContainText(pack);
  await page.evaluate(() => document.fonts.ready);
  for (const [width, height] of [[1380, 860], [980, 640], [640, 427]]) { // last: 960×640 at 150% WebView zoom
    await page.setViewportSize({ width, height });
    await expect(refresh).toBeInViewport({ ratio: 1 });
    const fits = await card.evaluate(el => {
      const frame = el.getBoundingClientRect(), title = el.querySelector('h3'), button = el.querySelector('button');
      const action = button.getBoundingClientRect();
      const inside = r => r.left >= frame.left && r.right <= frame.right && r.top >= frame.top && r.bottom <= frame.bottom;
      const range = document.createRange(); range.selectNodeContents(title);
      return inside(action) && button.scrollWidth <= button.clientWidth + 1 && [...range.getClientRects()].every(line =>
        inside(line) && (line.right <= action.left || line.left >= action.right || line.bottom <= action.top || line.top >= action.bottom));
    });
    expect(fits, `invitation and refresh at ${width}×${height}`).toBe(true);
    await refresh.click();
  }
  expect(await calls(page, 'get_network_info')).toHaveLength(4); // bootstrap + three unobstructed clicks
});

test('search filters server files by title or filename without rescanning and keeps actions targeted', async ({ page }) => {
  await openPackServer(page);
  await page.evaluate(() => {
    const f = window.fixture;
    f.boot.servers[1].status = 'stopped';
    const disk = {
      mod: Array.from({ length: 360 }, (_, i) => ({ file: `mod-${i}.jar`, title: `Mod ${i}`, enabled: true, sizeBytes: 1024 })),
      plugin: [{ file: 'hybrid-plugin.jar', title: 'Plugin', enabled: true, sizeBytes: 1024 }],
    };
    disk.mod[225] = { file: 'hidden-id-1.2.jar', title: 'Hybrid Aquatic', enabled: true, sizeBytes: 1024 };
    f.handlers.list_installed_content_cmd = ({ projectType }) => disk[projectType].map(row => ({ ...row }));
    f.handlers.toggle_content_cmd = ({ projectType, file }) => {
      const row = disk[projectType].find(r => r.file === file);
      row.enabled = false; row.file += '.disabled';
    };
    f.handlers.delete_content_cmd = ({ projectType, file }) => {
      disk[projectType] = disk[projectType].filter(row => row.file !== file);
    };
  });
  await tickServers(page); await filesTab(page).click();
  const files = panel(page), search = files.getByRole('searchbox', { name: 'Поиск файлов сервера' });
  await button(files, 'Моды').click();
  await expect(files).toContainText('Файлов на диске: 360');
  const readsBefore = (await serverReads(page)).length;
  await search.fill('  hYbRiD  ');
  await expect(files.getByRole('listitem')).toHaveCount(1);
  await expect(files.getByRole('listitem')).toContainText('Hybrid Aquatic');
  await expect(files).toContainText('Файлов на диске: 360 · Найдено: 1');
  expect(await serverReads(page)).toHaveLength(readsBefore);
  await button(files.getByRole('listitem'), 'Выкл').click();
  await expect(files.getByRole('listitem')).toContainText('hidden-id-1.2.jar.disabled');
  expect(await calls(page, 'toggle_content_cmd')).toEqual([{ ...target('3', 'mod'), file: 'hidden-id-1.2.jar' }]);
  await search.fill('HIDDEN-ID');
  await expect(files.getByRole('listitem')).toHaveCount(1);
  await button(files.getByRole('listitem'), 'Удалить').click();
  await expect(files).toContainText('Файлов на диске: 359 · Найдено: 0');
  await expect(files.getByRole('status')).toContainText('По вашему запросу файлы не найдены');
  expect(await calls(page, 'delete_content_cmd')).toEqual([{ ...target('3', 'mod'), file: 'hidden-id-1.2.jar.disabled' }]);
  await search.fill('hybrid');
  await button(files, 'Плагины').click();
  await expect(files.getByRole('listitem')).toContainText('hybrid-plugin.jar');
  await expect(search).toHaveValue('hybrid');
  await button(files, 'Очистить поиск').click();
  await expect(search).toHaveValue('');
  await expect(files.getByRole('listitem')).toHaveCount(1);
  await page.locator('.side-item').first().click();
  await expect(search).toHaveValue('');
});

test('server mod and plugin descriptions open by exact project or hash and preserve search and focus', async ({ page }) => {
  await openPackServer(page);
  await page.evaluate(() => {
    const f = window.fixture;
    f.handlers.list_installed_content_cmd = ({ projectType }) => projectType === 'mod'
      ? [{ file: 'Chunky-1.3.146.jar', title: 'Chunky', sha1: 'a'.repeat(40), enabled: true, sizeBytes: 100 }]
      : [{ file: 'plug.jar.disabled', title: 'Plugin', source: 'curseforge', projectId: '1234', enabled: false, sizeBytes: 100 }];
    f.handlers.get_catalog_description = ({ source, sha1, projectId }) => source === 'curseforge' ? `<h2>About ${projectId}</h2>` : `## About ${sha1 || projectId}`;
  });
  await filesTab(page).click();
  const files = panel(page), search = files.getByRole('searchbox', { name: 'Поиск файлов сервера' });
  await button(files, 'Моды').click();
  await search.fill('chun');
  const opener = button(files, 'Открыть описание: Chunky');
  await expect(opener).toBeVisible();
  expect(await calls(page, 'get_catalog_description')).toEqual([]);
  await opener.click();
  const detail = page.getByRole('region', { name: 'Страница проекта: Chunky' });
  await expect(detail).toContainText('Сервер: ' + pack);
  await expect(detail.getByRole('heading', { name: 'About ' + 'a'.repeat(40) })).toBeVisible();
  expect(await calls(page, 'get_catalog_description')).toEqual([{ source: 'modrinth', sha1: 'a'.repeat(40) }]);
  await expect(files).toBeHidden();
  await button(page, 'Назад к файлам сервера').click();
  await expect(opener).toBeFocused(); await expect(search).toHaveValue('chun');
  await search.fill('plugin'); await button(files, 'Плагины').click();
  const plugin = button(files, 'Plugin'); await plugin.press('Enter');
  await expect(page.getByRole('region', { name: 'Страница проекта: Plugin' })).toContainText('Отключён');
  await expect(page.getByRole('heading', { name: 'About 1234' })).toBeVisible();
  expect((await calls(page, 'get_catalog_description')).at(-1)).toEqual({ source: 'curseforge', projectId: '1234' });
  await button(page, 'Назад к файлам сервера').click(); await expect(plugin).toBeFocused();
  for (const command of ['search_catalog', 'install_catalog_item', 'toggle_content_cmd', 'delete_content_cmd']) expect(await calls(page, command)).toEqual([]);
});

test('a server change closes the old description and ignores its delayed response', async ({ page }) => {
  await openPackServer(page);
  await page.evaluate(() => {
    const f = window.fixture;
    f.handlers.list_installed_content_cmd = ({ targetId }) => [{ file: 'a.jar', title: targetId === '3' ? 'Old server mod' : 'New server mod', projectId: targetId === '3' ? 'OldId' : 'NewId', enabled: true, sizeBytes: 10 }];
    f.hold('get_catalog_description');
  });
  await filesTab(page).click();
  await button(panel(page), 'Old server mod').click();
  await expect(page.getByRole('region', { name: 'Описание проекта' })).toContainText('Загрузка');
  await page.locator('.side-item').first().click();
  await expect(page.getByRole('region', { name: 'Страница проекта: Old server mod' })).toHaveCount(0);
  await page.evaluate(() => window.fixture.pending.get_catalog_description[0].resolve('## Old response'));
  await expect(page.getByText('Old response')).toHaveCount(0);
});
