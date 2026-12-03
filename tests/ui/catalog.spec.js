import { test, expect, button, nav, start, calls, tickServers } from './helpers.js';

const open = async (page) => { await start(page); await nav(page, 'Каталог'); };
const cards = (page) => page.locator('.catalog-grid .mod-card');

test('filter, page, search and retry; ignore late results and errors from superseded searches', async ({ page }) => {
  await open(page);
  await expect(cards(page)).toHaveCount(24);
  await button(page, /Вперёд/).click();
  await expect(cards(page)).toHaveCount(2);
  await expect(cards(page).first()).toContainText('Project 25');
  await page.getByLabel('Загрузчик', { exact: true }).selectOption('forge');
  await expect(cards(page)).toHaveCount(24);
  expect((await calls(page, 'search_catalog')).at(-1)).toMatchObject({ loader: 'forge', offset: 0 });

  await page.evaluate(() => window.fixture.hold('search_catalog'));
  const query = page.getByLabel('Поиск в каталоге');
  for (const text of ['slow', 'fails late', 'latest']) {
    await query.fill(text);
    await query.press('Enter');
  }
  await expect(page.getByRole('status')).toHaveText('Загрузка каталога...');
  await expect(cards(page)).toHaveCount(0);
  await page.evaluate(() => {
    const { pending, hit } = window.fixture;
    pending.search_catalog[2].resolve({ hits: [hit('latest')], totalHits: 1 });
    pending.search_catalog[0].resolve({ hits: [hit('slow')], totalHits: 1 });
    pending.search_catalog[1].reject('obsolete error');
  });
  await expect(cards(page)).toHaveCount(1);
  await expect(cards(page)).toContainText('latest');
  await expect(page.getByText(/obsolete error/)).toHaveCount(0);
  await query.press('Enter');
  await page.evaluate(() => window.fixture.pending.search_catalog[3].reject('network offline'));
  await expect(page.getByRole('alert')).toContainText('network offline');
  await button(page, 'Повторить').click();
  await page.evaluate(() => window.fixture.pending.search_catalog[4].resolve({ hits: [], totalHits: 0 }));
  await expect(page.getByText(/Ничего не найдено/)).toBeVisible();
});

test('CurseForge without a key invalidates Modrinth search; saving the key resumes the correct source', async ({ page }) => {
  await open(page);
  await page.evaluate(() => window.fixture.hold('search_catalog'));
  await button(page, 'Найти').click();
  await button(page, 'CurseForge').click();
  await expect(button(page, 'Найти')).toBeDisabled();
  await page.evaluate(() => window.fixture.pending.search_catalog[0].resolve({ hits: [window.fixture.hit('wrong source')], totalHits: 99 }));
  await expect(page.locator('.kv').first()).not.toContainText('99');
  await page.locator('.catalog-grid input').fill('fixture-key');
  await button(page, 'Сохранить ключ и загрузить').click();
  await expect.poll(async () => (await calls(page, 'search_catalog')).at(-1)?.source).toBe('curseforge');
  await page.evaluate(() => window.fixture.pending.search_catalog[1].resolve({ hits: [window.fixture.hit('CF only')], totalHits: 1 }));
  await expect(cards(page)).toContainText('CF only');
});

test('contextual server target, manual filters and category survive server ticks; install uses the shown destination', async ({ page }) => {
  await start(page); await nav(page, 'Серверы');
  await page.locator('.side-item').filter({ hasText: 'Paper QA' }).click();
  await button(page, /Плагины .* и бэкапы/).click();
  await button(page, 'Из каталога').click();
  await expect(page.getByLabel('Выбранная цель')).toHaveValue('2');
  await expect(page.getByLabel('Загрузчик', { exact: true })).toHaveValue('paper');
  await page.getByLabel('Выбранная цель').selectOption('1');
  await expect(page.getByLabel('Загрузчик', { exact: true })).toHaveValue('fabric');
  await button(page, 'В клиент').click();
  await page.getByLabel('Выбранная цель').selectOption('forge');
  await expect(page.getByLabel('Версия Minecraft')).toHaveValue('1.20.1');
  await page.getByLabel('Версия Minecraft').selectOption('');
  await tickServers(page);
  await expect(page.getByLabel('Выбранная цель')).toHaveValue('forge');
  await expect(page.getByLabel('Версия Minecraft')).toHaveValue('');

  await page.evaluate(() => {
    const f = window.fixture;
    f.handlers.search_catalog = () => ({ hits: [f.hit('Plugin', 'mod')], totalHits: 1 }); // Modrinth v2 response
    f.hold('install_catalog_item');
  });
  await button(page, 'Плагины').click();
  await button(cards(page), 'Установить').click();
  expect((await calls(page, 'install_catalog_item')).at(-1)).toMatchObject({ projectId: 'Plugin', projectType: 'plugin', targetKind: 'server', targetId: '2', loader: 'paper', mcVersion: '1.21.1' });
  await expect(button(cards(page), 'Версии')).toBeDisabled();
  await page.evaluate(() => {
    window.fixture.defaults.list_installed_content_cmd = [{ projectId: 'Plugin', file: 'plugin.jar' }];
    window.fixture.pending.install_catalog_item[0].resolve(['plugin.jar']);
  });
  await expect(button(cards(page), 'Установлен')).toBeDisabled();
});

test('closing and reopening versions cannot mix files between projects', async ({ page }) => {
  await open(page);
  await page.evaluate(() => window.fixture.hold('get_catalog_versions'));
  await button(cards(page).nth(0), 'Версии').click();
  await expect(page.getByRole('dialog')).toHaveAccessibleName('Project 1');
  await page.keyboard.press('Escape');
  await expect(button(cards(page).nth(0), 'Версии')).toBeFocused();
  await button(cards(page).nth(1), 'Версии').click();
  await page.evaluate(() => {
    const v = (id) => [{ id, name: id, versionNumber: '1.0', loaders: [], gameVersions: [] }];
    window.fixture.pending.get_catalog_versions[1].resolve(v('current-file'));
    window.fixture.pending.get_catalog_versions[0].resolve(v('wrong-file'));
    window.fixture.handlers.install_catalog_item = () => ['current.jar'];
  });
  await expect(page.getByRole('dialog')).toContainText('current-file');
  await expect(page.getByRole('dialog')).not.toContainText('wrong-file');
  await button(page, 'Выбрать').click();
  expect((await calls(page, 'install_catalog_item')).at(-1)).toMatchObject({ projectId: 'Project 2', versionId: 'current-file' });
});

test('browse without profiles or servers; only modpacks install without a target', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = ({ boot, handlers }) => {
    const created = { ...boot.instances[0], id: 'new-pack', name: 'New pack' };
    boot.instances = []; boot.servers = [];
    handlers.install_modpack_from_catalog = () => ({ instance: created, skippedWarnings: [], downloadedFiles: 3 });
  }; });
  await open(page);
  await expect(page.getByLabel('Выбранная цель')).toBeDisabled();
  await expect(button(cards(page).first(), 'Установить')).toBeDisabled();
  await button(page, 'Сборки').click();
  await button(cards(page).first(), 'Скачать сборку').click();
  await expect(page.locator('.side-item.active')).toContainText('New pack');
});

test('late installed lists never mark a different target; shader and datapack requests use the right category', async ({ page }) => {
  await open(page);
  await page.evaluate(() => window.fixture.hold('list_installed_content_cmd'));
  await page.getByLabel('Выбранная цель').selectOption('forge');
  await button(page, 'Шейдеры').click();
  await expect.poll(async () => (await calls(page, 'list_installed_content_cmd')).at(-1)?.projectType).toBe('shader');
  await page.evaluate(() => {
    const pending = window.fixture.pending.list_installed_content_cmd;
    pending[1].resolve([]);
    pending[0].resolve([{ projectId: 'Project 1', file: 'old.jar' }]);
  });
  await expect(button(cards(page).first(), 'Установить')).toBeEnabled();
  expect((await calls(page, 'search_catalog')).at(-1)).toMatchObject({ projectType: 'shader', loader: null });
  await page.evaluate(() => { window.fixture.handlers.list_installed_content_cmd = () => []; });
  await button(page, 'Датапаки').click();
  await button(cards(page).first(), 'Версии').click();
  expect((await calls(page, 'get_catalog_versions')).at(-1)).toMatchObject({ projectType: 'datapack', loader: 'datapack' });
});

test('results and target remain reachable at minimum desktop size and at 150% effective scale', async ({ page }) => {
  await page.setViewportSize({ width: 960, height: 640 });
  await open(page);
  await expect(cards(page)).toHaveCount(24);
  const grid = page.locator('.catalog-grid');
  expect((await grid.boundingBox()).height).toBeGreaterThan((await cards(page).first().boundingBox()).height * 2);
  await expect(page.getByLabel('Выбранная цель')).toBeInViewport();
  await button(page, /Вперёд/).click();
  await expect(cards(page).first()).toBeInViewport();
  await page.setViewportSize({ width: 640, height: 427 }); // logical viewport of 960x640 at WebView zoom 1.5
  await button(page, /Назад/).click();
  await expect(cards(page)).toHaveCount(24);
  await button(cards(page).last(), 'Версии').click();
  await expect(button(page, 'Закрыть')).toBeInViewport();
  await page.keyboard.press('Escape');
  await page.getByLabel('Выбранная цель').selectOption('forge');
  expect(await grid.evaluate((el) => el.scrollWidth <= el.clientWidth + 1)).toBe(true);
});

test('an in-flight installation stays locked after leaving and re-entering the catalog', async ({ page }) => {
  await open(page);
  await page.evaluate(() => window.fixture.hold('install_catalog_item'));
  await button(cards(page).first(), 'Установить').click();
  await nav(page, 'Миры'); await nav(page, 'Каталог');
  await expect(button(cards(page).nth(1), 'Установить')).toBeDisabled();
  await page.evaluate(() => {
    window.fixture.defaults.list_installed_content_cmd = [{ projectId: 'Project 1', file: 'first.jar' }];
    window.fixture.pending.install_catalog_item[0].resolve(['first.jar']);
  });
  await expect(button(cards(page).first(), 'Установлен')).toBeDisabled();
  await expect(button(cards(page).nth(1), 'Установить')).toBeEnabled();
  expect(await calls(page, 'install_catalog_item')).toHaveLength(1);
});
