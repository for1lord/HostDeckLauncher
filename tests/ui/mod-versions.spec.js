import { test, expect, button, nav, start, calls, tickServers } from './helpers.js';

const dialog = page => page.getByRole('dialog', { name: 'Версия мода' });
const row = (page, title) => page.locator('.inst-item').filter({ has: button(page, title) });
const content = page => button(page, /^Контент \(/).click();

async function fixture(page) {
  await page.addInitScript(() => { window.configureFixture = f => {
    const lib = { file: 'library-2.jar', title: 'Library', versionId: 'v2', versionNumber: '2', projectId: 'Pr1', source: 'modrinth', enabled: true, sizeBytes: 512, sha1: '2'.repeat(40) };
    f.disk = { 'instance:fabric-smp-1': [{ ...lib }, { ...lib, file: 'extra.jar', title: 'Extra', projectId: 'Other' }], 'instance:forge': [{ ...lib }],
      'server:2': [{ ...lib, file: 'library-2.jar.disabled', enabled: false, source: null, projectId: null, versionId: null }] };
    Object.assign(f.boot.servers[1], { core: 'fabric', mcVersion: '1.20.1', name: 'Version QA', status: 'running' });
    f.boot.settings.autoUpdateMods = true;
    f.handlers.list_installed_content_cmd = ({ targetKind, targetId, projectType }) => projectType === 'mod' ? (f.disk[`${targetKind}:${targetId}`] || []) : [];
    f.versions = ['2','1'].map(v => ({ id: `v${v}`, versionNumber: v, name: `Release ${v}`, fileName: `library-${v}.jar`, sha1: v.repeat(40), loaders: ['fabric'], gameVersions: ['1.21.4'] }));
    f.handlers.list_mod_versions = () => f.versions;
    f.handlers.change_mod_version = ({ target: t, selection: s }) => {
      const item = f.disk[`${t.targetKind}:${t.targetId}`].find(m => m.file === t.file && m.sha1 === t.sha1);
      if (!item) throw new Error('stale mod');
      if (s.kind === 'pin') item.versionPinned = s.pinned;
      else { const ver = s.versionId === 'v2' ? '2' : '1'; Object.assign(item, { file: `library-${ver}.jar` + (item.enabled ? '' : '.disabled'), sha1: ver.repeat(40),
        versionNumber: ver, versionId: s.versionId, versionPinned: !s.automatic }); }
      return item.file;
    };
    f.handlers.get_catalog_versions = () => f.versions;
    f.defaults.launch_instance_cmd = null;
  }; });
  await start(page);
}

test('select an older profile mod from its row, keep it pinned on launch, then opt back into automatic updates', async ({ page }) => {
  await fixture(page); await content(page);
  const mod = row(page, 'Library'); await button(mod, 'Версии').click();
  const d = dialog(page); await expect(d).toContainText('Профиль: Fabric SMP 1.21.4 · fabric · Minecraft 1.21.4');
  const target = { targetKind: 'instance', targetId: 'fabric-smp-1', loader: 'fabric', mcVersion: '1.21.4', file: 'library-2.jar', sha1: '2'.repeat(40) };
  expect(await calls(page, 'list_mod_versions')).toEqual([{ target }]);
  await d.getByLabel('Совместимая версия').selectOption('v2'); await expect(button(d, 'Установить версию')).toBeDisabled();
  await d.getByLabel('Совместимая версия').selectOption('v1'); await button(d, 'Установить версию').click();
  await expect(mod).toContainText('library-1.jar'); await expect(mod).toContainText('Версия закреплена');
  expect(await calls(page, 'change_mod_version')).toEqual([{ target, selection: { kind: 'catalog', versionId: 'v1' } }]);
  await button(page, 'Обзор').click(); await button(page, 'Играть').click();
  await expect.poll(async () => (await calls(page, 'launch_instance_cmd')).length).toBe(1);
  expect((await calls(page, 'get_catalog_versions')).map(c => c.projectId)).toEqual(['Other']);
  await content(page); await button(mod, 'Версии').click(); await button(d, 'Снять закрепление').click(); await expect(mod).not.toContainText('закреплена');
  await button(page, 'Обзор').click(); await button(page, 'Играть').click();
  await expect.poll(async () => (await calls(page, 'launch_instance_cmd')).length).toBe(2);
  expect((await calls(page, 'change_mod_version')).at(-1)).toMatchObject({ target: { ...target, file: 'library-1.jar', sha1: '1'.repeat(40) }, selection: { kind: 'catalog', versionId: 'v2', automatic: true } });
  expect(await calls(page, 'install_catalog_item')).toEqual([]);
});

test('a long version history scrolls inside the dialog, including at the smallest launcher size with 150% zoom', async ({ page }) => {
  await fixture(page);
  await page.evaluate(() => {
    const f = window.fixture;
    f.versions = Array.from({ length: 100 }, (_, i) => ({ ...f.versions[0], id: `release-${i}`, sha1: null,
      versionNumber: i === 50 ? 'Long release name '.repeat(12) : `1.${99 - i}`, fileName: `library-${i}.jar` }));
  });
  await content(page); await button(row(page, 'Library'), 'Версии').click();
  const d = dialog(page), list = d.getByRole('listbox', { name: 'Совместимая версия' });
  await expect(list.getByRole('option')).toHaveCount(100); // No separate OS combobox popup, no truncated history.
  for (const [width, height] of [[1380, 640], [640, 427]]) {
    await page.setViewportSize({ width, height });
    await expect(d).toBeInViewport({ ratio: 1 });
    await expect(list).toBeInViewport({ ratio: 1 });
    expect(await list.evaluate(el => el.scrollHeight > el.clientHeight)).toBe(true);
  }
  await expect(button(d, 'Установить версию')).toBeDisabled();
  await list.press('End'); await expect(list).toHaveValue('release-99');
  await expect.poll(() => list.evaluate(el => el.scrollTop)).toBeGreaterThan(0);
  expect(await calls(page, 'change_mod_version')).toHaveLength(0);
  await button(d, 'Установить версию').click();
  expect((await calls(page, 'change_mod_version')).at(-1)).toMatchObject({ selection: { kind: 'catalog', versionId: 'release-99' } });
});

test('stopped server file can be replaced with a local JAR after an exact catalog lookup misses; it stays disabled', async ({ page }) => {
  await fixture(page); await nav(page, /^Серверы/); await page.locator('.sidebar .side-item').filter({ hasText: 'Version QA' }).click();
  await button(page, 'Моды, плагины и бэкапы').click(); const region = page.getByRole('region', { name: 'Файлы сервера' });
  await expect(button(region, 'Версии')).toBeDisabled();
  await page.evaluate(() => { const f = window.fixture; f.boot.servers[1].status = 'stopped'; f.handlers.list_mod_versions = () => { throw new Error('Не найден по SHA-1'); };
    Object.assign(f.defaults, { begin_dropped_file: 'staged-jar', append_dropped_file: null, discard_dropped_file: null }); });
  await tickServers(page); await button(region, 'Версии').click(); const d = dialog(page);
  await expect(d).toContainText('Сервер S2 · fabric · Minecraft 1.20.1'); await expect(d.getByRole('alert')).toContainText('SHA-1');
  await d.getByLabel('Или свой JAR').setInputFiles({ name: 'wrong.zip', mimeType: 'application/zip', buffer: Buffer.from('file') });
  await expect(button(d, 'Установить версию')).toBeDisabled();
  await d.getByLabel('Или свой JAR').setInputFiles({ name: 'custom.jar', mimeType: 'application/java-archive', buffer: Buffer.from('bytes') });
  await button(d, 'Установить версию').click(); await expect(d).toHaveCount(0);
  const target = { targetKind: 'server', targetId: '2', loader: 'fabric', mcVersion: '1.20.1', file: 'library-2.jar.disabled', sha1: '2'.repeat(40) };
  expect(await calls(page, 'change_mod_version')).toEqual([{ target, selection: { kind: 'local', token: 'staged-jar' } }]);
  await expect(region).toContainText('library-1.jar.disabled'); await expect(region).toContainText('Версия закреплена');
  await button(region, 'Плагины').click(); await expect(button(region, 'Версии')).toHaveCount(0);
  for (const cmd of ['install_dropped_file', 'install_catalog_item', 'start_server_cmd', 'sync_companion_server_cmd']) expect(await calls(page, cmd)).toEqual([]);
});

test('late lists, failed saves and retry stay with the selected mod; no silent latest install', async ({ page }) => {
  await fixture(page); await content(page); await page.evaluate(() => window.fixture.hold('list_mod_versions'));
  await button(row(page, 'Library'), 'Версии').click(); await page.keyboard.press('Escape');
  await button(row(page, 'Extra'), 'Версии').click();
  await page.evaluate(() => { const f = window.fixture; f.pending.list_mod_versions[0].resolve([{ id: 'wrong', versionNumber: 'Obsolete' }]); f.pending.list_mod_versions[1].resolve(f.versions);
    f.hold('change_mod_version'); });
  const d = dialog(page); await expect(d).not.toContainText('Obsolete'); await expect(d).toContainText('Extra');
  await d.getByLabel('Совместимая версия').selectOption('v1'); await button(d, 'Установить версию').click();
  await expect(button(d, 'Сохранение…')).toBeDisabled(); await page.keyboard.press('Escape'); await expect(d).toBeVisible();
  await page.evaluate(() => window.fixture.pending.change_mod_version[0].reject('Не совпадает ID мода'));
  await expect(d.getByRole('alert')).toContainText('Не совпадает ID мода'); await button(d, 'Установить версию').click();
  await page.evaluate(() => window.fixture.pending.change_mod_version[1].resolve('extra-1.jar')); await expect(d).toHaveCount(0);
  const writes = await calls(page, 'change_mod_version'); expect(writes).toHaveLength(2); expect(writes[1]).toEqual(writes[0]);
  expect(writes[0]).toMatchObject({ target: { targetKind: 'instance', targetId: 'fabric-smp-1', file: 'extra.jar' }, selection: { kind: 'catalog', versionId: 'v1' } });
});
