import { selectCatalogFilter, catalogNav, openCatalogControls, openCatalogMenu, catalogChoice, test, expect, button, nav, start, calls, tickServers } from './helpers.js';

const open = async (page) => { await start(page); await catalogNav(page); };
const cards = (page) => page.locator('.catalog-grid .mod-card');
const downloads = (page) => page.getByRole('region', { name: 'Загрузки' });
const progress = (page, event, cmd = 'install_catalog_item', attempt = 0) =>
  page.evaluate(([event, cmd, attempt]) => window.fixture.pending[cmd][attempt].progress(event), [event, cmd, attempt]);

test('filter, page, search and retry; ignore late results and errors from superseded searches', async ({ page }) => {
  await open(page);
  await expect(cards(page)).toHaveCount(24);
  await button(page, /Вперёд/).click();
  await expect(cards(page)).toHaveCount(2);
  await expect(cards(page).first()).toContainText('Project 25');
  await openCatalogControls(page); await selectCatalogFilter(page.getByLabel('Загрузчик', { exact: true }), 'forge');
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
  await page.getByLabel('Профиль или сервер для установки').selectOption('forge');
  await openCatalogControls(page); await selectCatalogFilter(page.getByLabel('Загрузчик', { exact: true }), 'quilt');
  await page.getByLabel('Поиск в каталоге').fill('iris');
  await page.evaluate(() => window.fixture.hold('search_catalog'));
  await page.getByLabel('Поиск в каталоге').press('Enter');
  await catalogChoice(page, 'CurseForge');
  await expect(page.getByLabel('Поиск в каталоге')).toBeVisible();
  expect((await calls(page, 'list_catalog_categories')).some(c => c.source === 'curseforge')).toBe(false);
  await page.evaluate(() => window.fixture.pending.search_catalog[0].resolve({ hits: [window.fixture.hit('wrong source')], totalHits: 99 }));
  await expect(cards(page)).toHaveCount(0);
  await expect(page.getByText('wrong source')).toHaveCount(0);
  await expect(page.locator('.catalog-grid input')).toHaveCount(0);
  await page.getByLabel('Поиск в каталоге').fill('iris shaders'); // typed while the source is locked
  await button(page, 'Настроить CurseForge').click();
  const key = page.getByLabel(/API-ключ CurseForge/);
  await expect(key).toBeFocused();
  await key.fill('fixture-key');
  await page.evaluate(() => {
    const f = window.fixture, save = f.handlers.update_settings;
    f.handlers.update_settings = () => { f.handlers.update_settings = save; throw Error('read-only settings'); };
  });
  await button(page, 'Сохранить и вернуться в каталог').click();
  await expect(page.locator('.toast.err')).toContainText('read-only settings');
  await expect(key).toHaveValue('fixture-key');
  await key.press('Enter');
  await expect(page.getByLabel('Профиль или сервер для установки')).toHaveValue('forge');
  await expect(page.getByLabel('Поиск в каталоге')).toHaveValue('iris shaders');
  await expect.poll(async () => (await calls(page, 'search_catalog')).at(-1)?.source).toBe('curseforge');
  await page.evaluate(() => window.fixture.pending.search_catalog[1].resolve({ hits: [window.fixture.hit('CF only')], totalHits: 1 }));
  await expect(cards(page)).toContainText('CF only');
  expect((await calls(page, 'list_catalog_categories')).at(-1)).toMatchObject({ source: 'curseforge', projectType: 'mod' });
  expect((await calls(page, 'search_catalog')).at(-1)).toMatchObject({ source: 'curseforge', query: 'iris shaders', loader: 'quilt', mcVersion: '1.20.1' });
});

test('returning from key settings without saving keeps the server and project category', async ({ page }) => {
  await open(page);
  await catalogChoice(page, 'Плагины');
  await openCatalogControls(page); await selectCatalogFilter(page.getByLabel('Сортировка'), 'updated');
  await catalogChoice(page, 'CurseForge');
  await button(page, 'Настроить CurseForge').click();
  await catalogNav(page); // no key saved: no request and no switch back to the client
  await expect(page.getByLabel('Профиль или сервер для установки')).toHaveValue('2');
  await openCatalogMenu(page, 'Источник и тип контента');
  await expect(button(page, 'Плагины')).toHaveAttribute('aria-pressed', 'true');
  await expect(page.getByLabel('Сортировка')).toHaveAttribute('data-value', 'updated');
  await expect(button(page, 'Настроить CurseForge')).toBeVisible();
  expect(await calls(page, 'update_settings')).toHaveLength(0);
  expect((await calls(page, 'search_catalog')).some((c) => c.source === 'curseforge')).toBe(false);
});

test('contextual server target, manual filters and category survive server ticks; install uses the shown destination', async ({ page }) => {
  await start(page); await nav(page, 'Серверы');
  await page.locator('.side-item').filter({ hasText: 'Paper QA' }).click();
  await button(page, 'Моды, плагины и бэкапы').click();
  await button(page, 'Из каталога').click();
  await openCatalogControls(page);
  await expect(page.getByLabel('Профиль или сервер для установки')).toHaveValue('2');
  await expect(page.getByLabel('Загрузчик', { exact: true })).toHaveAttribute('data-value', 'paper');
  await page.getByLabel('Профиль или сервер для установки').selectOption('1');
  await expect(page.getByLabel('Загрузчик', { exact: true })).toHaveAttribute('data-value', 'fabric');
  await page.locator('.filter-menu summary').click();
  await button(page, 'В клиент').click();
  await page.getByLabel('Профиль или сервер для установки').selectOption('forge');
  await expect(page.getByLabel('Версия Minecraft')).toHaveAttribute('data-value', '1.20.1');
  await openCatalogControls(page); await selectCatalogFilter(page.getByLabel('Версия Minecraft'), '');
  await tickServers(page);
  await expect(page.getByLabel('Профиль или сервер для установки')).toHaveValue('forge');
  await expect(page.getByLabel('Версия Minecraft')).toHaveAttribute('data-value', '');

  await page.evaluate(() => {
    const f = window.fixture;
    f.handlers.search_catalog = () => ({ hits: [f.hit('Plugin', 'mod')], totalHits: 1 }); // Modrinth v2 response
    f.hold('install_catalog_item');
  });
  await catalogChoice(page, 'Плагины');
  await button(cards(page), 'Установить').click();
  expect((await calls(page, 'install_catalog_item')).at(-1)).toMatchObject({ projectId: 'Plugin', projectType: 'plugin', targetKind: 'server', targetId: '2', loader: 'paper', mcVersion: '1.21.1' });
  await expect(button(cards(page), 'Версии')).toBeDisabled();
  await page.evaluate(() => {
    window.fixture.defaults.list_installed_content_cmd = [{ projectId: 'Plugin', file: 'plugin.jar' }];
    window.fixture.pending.install_catalog_item[0].resolve({ installedFiles: ['plugin.jar'], skippedWarnings: [] });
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
    window.fixture.handlers.install_catalog_item = () => ({ installedFiles: ['current.jar'], skippedWarnings: [] });
  });
  await expect(page.getByRole('dialog')).toContainText('current-file');
  await expect(page.getByRole('dialog')).not.toContainText('wrong-file');
  await button(page, 'Выбрать').click();
  expect((await calls(page, 'install_catalog_item')).at(-1)).toMatchObject({ projectId: 'Project 2', versionId: 'current-file' });
});

test('a modpack needs no existing target; its archive, manifest progress and final warning belong to the new profile', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = ({ boot, hold }) => {
    window.newPack = { ...boot.instances[0], id: 'new-pack', name: 'New pack' };
    boot.instances = []; boot.servers = [];
    hold('install_modpack_from_catalog');
  }; });
  await open(page);
  await expect(page.getByLabel('Профиль или сервер для установки')).toBeDisabled();
  await expect(button(cards(page).first(), 'Установить')).toBeDisabled();
  await catalogChoice(page, 'Сборки');
  await button(cards(page).first(), 'Скачать сборку').click();
  const panel = downloads(page);
  await expect(panel).toContainText('Новый профиль');
  await progress(page, { kind: 'file', file: 'pack.mrpack', stage: 'downloading', received: 100, total: 100 }, 'install_modpack_from_catalog');
  await expect(panel).toContainText('pack.mrpack');
  await progress(page, { kind: 'importing' }, 'install_modpack_from_catalog');
  await expect(panel).toContainText('Установка сборки');
  await expect(panel.getByRole('progressbar')).toHaveCount(0);
  await progress(page, { kind: 'packFiles', processed: 1, total: 4 }, 'install_modpack_from_catalog');
  await expect(panel).toContainText('Обработано файлов: 1 из 4');
  await expect(panel.getByRole('progressbar')).toHaveAttribute('value', '25');
  await page.evaluate(() => window.fixture.pending.install_modpack_from_catalog[0].resolve({
    instance: window.newPack, skippedWarnings: ['manual.jar: требуется ручная загрузка'], downloadedFiles: 3,
  }));
  await expect(page.locator('.side-item.active')).toContainText('New pack');
  await catalogNav(page);
  await expect(panel).toContainText('С предупреждениями');
  await expect(panel).toContainText('Профиль «New pack» создан. Скачано файлов: 3.');
  await expect(panel).toContainText('manual.jar');
});

test('late installed lists never mark a different target; shader and datapack requests use the right category', async ({ page }) => {
  await open(page);
  await page.evaluate(() => window.fixture.hold('list_installed_content_cmd'));
  await page.getByLabel('Профиль или сервер для установки').selectOption('forge');
  await catalogChoice(page, 'Шейдеры');
  await expect.poll(async () => (await calls(page, 'list_installed_content_cmd')).at(-1)?.projectType).toBe('shader');
  await page.evaluate(() => {
    const pending = window.fixture.pending.list_installed_content_cmd;
    pending[1].resolve([]);
    pending[0].resolve([{ projectId: 'Project 1', file: 'old.jar' }]);
  });
  await expect(button(cards(page).first(), 'Установить')).toBeEnabled();
  expect((await calls(page, 'search_catalog')).at(-1)).toMatchObject({ projectType: 'shader', loader: null });
  await page.evaluate(() => { window.fixture.handlers.list_installed_content_cmd = () => []; });
  await catalogChoice(page, 'Датапаки');
  await button(cards(page).first(), 'Версии').click();
  expect((await calls(page, 'get_catalog_versions')).at(-1)).toMatchObject({ projectType: 'datapack', loader: 'datapack' });
});

test('results and target remain reachable at minimum desktop size and at 150% effective scale', async ({ page }) => {
  await page.setViewportSize({ width: 960, height: 640 });
  await open(page);
  await expect(cards(page)).toHaveCount(24);
  const grid = page.locator('.catalog-grid');
  expect((await grid.boundingBox()).height).toBeGreaterThan((await cards(page).first().boundingBox()).height * 2);
  await expect(page.getByLabel('Профиль или сервер для установки')).toBeInViewport();
  await button(page, /Вперёд/).click();
  await expect(cards(page).first()).toBeInViewport();
  await page.setViewportSize({ width: 640, height: 427 }); // logical viewport of 960x640 at WebView zoom 1.5
  await button(page, /Назад/).click();
  await expect(cards(page)).toHaveCount(24);
  await button(cards(page).last(), 'Версии').click();
  await expect(button(page, 'Закрыть')).toBeInViewport();
  await page.keyboard.press('Escape');
  await page.getByLabel('Профиль или сервер для установки').selectOption('forge');
  expect(await grid.evaluate((el) => el.scrollWidth <= el.clientWidth + 1)).toBe(true);
});

test('file progress and the per-project install lock follow the original mod across target changes and catalog remounts', async ({ page }) => {
  await open(page);
  const panel = downloads(page);
  await expect(panel).toHaveText(/Загрузок пока нет/);
  await expect(page.locator('.catalog-layout aside')).not.toContainText(/Найдено в|Автоустановка|обязательные зависимости/);
  await page.evaluate(() => window.fixture.hold('install_catalog_item'));
  await button(cards(page).first(), 'Установить').click();
  await expect(panel).toContainText('Подготовка');
  await expect(panel).toContainText('Project 1');
  await expect(panel).toContainText('Профиль: Fabric SMP 1.21.4');
  await progress(page, { kind: 'file', stage: 'checking', file: 'first.jar' });
  await expect(panel).toContainText('Проверка файла');
  const file = { kind: 'file', stage: 'downloading', file: 'first.jar', received: 1024, total: 4096 };
  await progress(page, file);
  await expect(panel.getByRole('progressbar', { name: 'Скачивание: first.jar' })).toHaveAttribute('value', '25');
  await expect(panel).toContainText('1 КиБ из 4 КиБ');
  await page.evaluate(() => window.fixture.emit('task-progress', { taskId: 'java', label: 'Загрузка Java', pct: 86, done: false }));
  await expect(page.locator('.topbar')).toContainText('Загрузка Java');
  await expect(panel).not.toContainText('Java');
  await expect(panel).toContainText('25%');
  await page.getByLabel('Профиль или сервер для установки').selectOption('forge');
  await expect(panel).not.toContainText('Forge QA');
  await expect(button(cards(page).first(), 'Установить')).toBeEnabled();
  await progress(page, { ...file, received: 4096 });
  await expect(panel).toContainText('100%'); // only this file is complete
  await progress(page, { kind: 'dependency', project: 'fabric-api' });
  await expect(panel).toContainText('Подбор зависимости');
  await nav(page, 'Миры');
  await progress(page, { ...file, file: 'fabric-api.jar', received: 2048, total: null });
  await catalogNav(page);
  await expect(panel).toContainText('fabric-api.jar');
  await expect(panel).toContainText('Получено: 2 КиБ');
  await expect(panel).not.toContainText('%');
  await expect(panel.getByRole('progressbar')).toHaveCount(0);
  await expect(button(cards(page).nth(1), 'Установить')).toBeEnabled();
  await progress(page, { kind: 'file', stage: 'saving', file: 'fabric-api.jar' });
  await expect(panel).toContainText('Сохранение файла');
  await page.evaluate(() => {
    window.fixture.defaults.list_installed_content_cmd = [{ projectId: 'Project 1', file: 'first.jar' }];
    window.fixture.pending.install_catalog_item[0].resolve({ installedFiles: ['first.jar', 'fabric-api.jar'], skippedWarnings: [] });
  });
  await expect(panel).toContainText('Установлено файлов: 2');
  await expect(button(cards(page).first(), 'Установлен')).toBeDisabled();
  await expect(button(cards(page).nth(1), 'Установить')).toBeEnabled();
  expect(await calls(page, 'install_catalog_item')).toHaveLength(1);
});

test('versioned CurseForge install: error, retry, late progress isolation and clear finished entries only', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = ({ boot, hold }) => {
    boot.hasEmbeddedCfKey = true;
    hold('install_catalog_item');
  }; });
  await open(page);
  await catalogChoice(page, 'CurseForge');
  await button(page, 'На сервер').click();
  const card = cards(page).nth(1), panel = downloads(page);
  await button(card, 'Версии').click();
  await button(page, 'Выбрать').click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(panel).toContainText('Project 2 · 1.0');
  await expect(panel).toContainText('CurseForge · Сервер: SMP Companion');
  expect((await calls(page, 'install_catalog_item')).at(-1)).toMatchObject({ source: 'curseforge', versionId: 'v-Project 2', targetId: '1' });
  await page.evaluate(() => window.fixture.pending.install_catalog_item[0].reject('HTTP 503'));
  await expect(panel).toContainText('Ошибка');
  await expect(panel).toContainText('HTTP 503');
  await button(card, 'Установить').click();
  await expect(panel.getByRole('listitem')).toHaveCount(2);
  await progress(page, { kind: 'file', stage: 'saving', file: 'old-attempt.jar' });
  await expect(panel).not.toContainText('old-attempt.jar');
  await expect(panel.getByRole('listitem').first()).toContainText('Подготовка');
  await button(panel, 'Очистить завершённые загрузки').click();
  await expect(panel.getByRole('listitem')).toHaveCount(1);
  await expect(button(card, 'Загрузка...')).toBeDisabled();
  await page.evaluate(() => window.fixture.pending.install_catalog_item[1].resolve({
    installedFiles: ['main.jar'], skippedWarnings: ['Зависимость lib: нет совместимой версии'],
  }));
  await expect(panel).toContainText('С предупреждениями');
  await expect(panel).toContainText('Зависимость lib: нет совместимой версии');
  await button(panel, 'Очистить завершённые загрузки').click();
  await expect(panel).toContainText('Загрузок пока нет');
});

test('download history is bounded and scrolls without displacing the target or overflowing a narrow catalog', async ({ page }) => {
  await page.setViewportSize({ width: 960, height: 640 });
  await open(page);
  await page.evaluate(() => {
    window.fixture.handlers.install_catalog_item = ({ projectId }) => ({ installedFiles: [`${projectId}.jar`], skippedWarnings: [] });
  });
  for (let i = 0; i < 10; i++) await button(cards(page).nth(i), 'Установить').click();
  await page.evaluate(() => window.fixture.hold('install_catalog_item'));
  await button(cards(page).nth(10), 'Установить').click();
  const panel = downloads(page), entries = panel.getByRole('listitem');
  await expect(entries).toHaveCount(10);
  await expect(entries.first()).toContainText('Project 11');
  await expect(entries.last()).toContainText('Project 2');
  await progress(page, { kind: 'file', stage: 'downloading', file: `mod-${'long'.repeat(30)}.jar`, received: 123, total: 1234 });
  await expect(panel.getByRole('progressbar')).toBeInViewport();
  await expect(page.getByLabel('Профиль или сервер для установки')).toBeInViewport();
  expect(await panel.getByRole('list').evaluate((el) => el.scrollHeight > el.clientHeight && el.scrollWidth <= el.clientWidth + 1)).toBe(true);
  await page.setViewportSize({ width: 640, height: 427 });
  await page.getByLabel('Профиль или сервер для установки').selectOption('forge');
  await button(panel, 'Очистить завершённые загрузки').click();
  await expect(entries).toHaveCount(1);
  await expect(entries.first()).toContainText('Профиль: Fabric SMP 1.21.4');
  expect(await panel.evaluate((el) => el.scrollWidth <= el.clientWidth + 1)).toBe(true);
});
