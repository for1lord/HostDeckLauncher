import { selectCatalogFilter, catalogNav, openCatalogControls, openCatalogMenu, catalogChoice, test, expect, button, nav, start, calls, tickServers } from './helpers.js';

const open = async (page) => { await start(page); await catalogNav(page); };
const cards = (page) => page.locator('.catalog-grid article');
const picker = (page) => page.getByRole('region', { name: 'Выбор категории' });
const categoryTrigger = (page) => page.locator('.category-menu summary');
const openCategories = async (page) => { const menu = page.locator('.category-menu'); if (!await menu.evaluate(el => el.open)) await categoryTrigger(page).click(); };
const lastSearch = async (page) => (await calls(page, 'search_catalog')).at(-1);
const size = (page) => page.getByLabel('Проектов на странице');

for (const [source, provider] of [['modrinth', 'Modrinth'], ['curseforge', 'CurseForge']]) {
  test(`${provider}: all six types use their provider topics, not tags from the results`, async ({ page }) => {
    await page.addInitScript(() => { window.configureFixture = ({ boot, handlers }) => {
      boot.hasEmbeddedCfKey = true;
      handlers.list_catalog_categories = ({ source, projectType }) => [{
        id: source === 'modrinth' ? `topic-${projectType}` : String(1000 + ['mod','plugin','modpack','shader','resourcepack','datapack'].indexOf(projectType)),
        name: `${source} ${projectType} topic`, group: 'New group',
      }];
    }; });
    await open(page);
    await catalogChoice(page, provider);
    for (const [i, [type, tab]] of [['mod', 'Моды'], ['plugin', 'Плагины'], ['modpack', 'Сборки'],
      ['shader', 'Шейдеры'], ['resourcepack', 'Ресурспаки'], ['datapack', 'Датапаки']].entries()) {
      await catalogChoice(page, tab);
      await openCategories(page);
      const topics = picker(page);
      await expect(button(topics, 'Все категории')).toHaveAttribute('aria-pressed', 'true');
      await expect(topics.getByRole('heading', { name: 'New group' })).toBeVisible();
      expect(await lastSearch(page)).toMatchObject({ source, projectType: type, category: null });
      await button(topics, `${source} ${type} topic`).click();
      expect(await lastSearch(page)).toMatchObject({ source, projectType: type, category: source === 'modrinth' ? `topic-${type}` : String(1000 + i) });
      await expect(cards(page)).toHaveCount(24); // these hits have no category tags
    }
    expect((await calls(page, 'list_catalog_categories')).filter(c => c.source === source)).toHaveLength(6);
  });
}

test('selecting a theme replaces only that filter; count and page numbers describe the entire filtered search', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = ({ defaults, handlers, hit }) => {
    defaults.list_catalog_categories = ['magic', 'adventure'].map(name => ({ id: name, name }));
    handlers.search_catalog = ({ query, category, offset, limit }) => {
      const totalHits = category === 'magic' ? 55 : category === 'adventure' ? 37 : 101;
      return { totalHits, hits: Array.from({ length: Math.min(limit, totalHits - offset) }, (_, i) => hit(`${query} ${offset + i + 1}`)) };
    };
  }; });
  await open(page);
  const q = page.getByLabel('Поиск в каталоге'), topics = picker(page);
  await q.fill('forest'); await q.press('Enter');
  await openCatalogControls(page); await selectCatalogFilter(page.getByLabel('Сортировка'), 'updated');
  await openCatalogControls(page); await button(page, 'Только серверные').click();
  await size(page).selectOption('12');
  const filters = { source: 'modrinth', projectType: 'mod', query: 'forest', mcVersion: '1.21.4', loader: 'fabric', sort: 'updated', serverOnly: true, limit: 12 };
  await openCategories(page); await button(topics, 'Магия').click();
  await expect(page.locator('.results-bar')).toContainText('Найдено: 55');
  await button(page, 'Страница 5').click();
  await expect(cards(page)).toHaveCount(7);
  await expect(cards(page).first()).toContainText('forest 49');
  expect(await lastSearch(page)).toMatchObject({ ...filters, category: 'magic', offset: 48 });
  await expect(button(page, 'Страница 5')).toHaveAttribute('aria-current', 'page');
  await openCategories(page); await button(topics, 'Приключения').click();
  await openCategories(page); await expect(button(topics, 'Магия')).toHaveAttribute('aria-pressed', 'false');
  await expect(page.locator('.results-bar')).toContainText('Найдено: 37');
  await expect(button(page, 'Страница 4')).toBeVisible();
  await expect(button(page, 'Страница 5')).toHaveCount(0);
  expect(await lastSearch(page)).toMatchObject({ ...filters, category: 'adventure', offset: 0 });
  await categoryTrigger(page).click();
  await expect(topics).toBeHidden();
  await categoryTrigger(page).click();
  await button(topics, 'Все категории').click();
  expect(await lastSearch(page)).toMatchObject({ ...filters, category: null, offset: 0 });
  await expect(page.locator('.results-bar')).toContainText('Найдено: 101');
  await expect(button(page, 'Страница 9')).toBeVisible();
  expect(await calls(page, 'list_catalog_categories')).toHaveLength(1);
});

test('version picker supports search, channel filter, date ordering and dependency hints', async ({ page }) => {
  await page.addInitScript(() => {
    window.configureFixture = ({ handlers }) => {
      handlers.get_catalog_versions = () => [
        { id: 'old', versionNumber: '1.0.0', name: 'Old build', fileName: 'old.jar', gameVersions: ['1.20.1'], loaders: ['fabric'], dependencies: [] },
        { id: 'beta', versionNumber: '2.0.0-beta', name: 'Beta build', fileName: 'beta.jar', gameVersions: ['1.21.4'], loaders: ['fabric'],
          datePublished: '2026-12-20T12:00:00Z', versionType: 'beta',
          dependencies: [{ projectId: 'fabric-api', versionId: null, dependencyType: 'required' }] },
        { id: 'release', versionNumber: '1.2.0', name: 'Release build', fileName: 'release.jar', gameVersions: ['1.21.4'], loaders: ['fabric'],
          datePublished: '2026-12-25T12:00:00Z', versionType: 'release',
          dependencies: [{ projectId: 'fabric-api', versionId: null, dependencyType: 'required' }, { projectId: 'modmenu', versionId: null, dependencyType: 'optional' }] },
      ];
    };
  });
  await open(page);
  await button(page.locator('.mod-card').first(), 'Версии').click();
  const dialog = page.getByRole('dialog');
  const rows = dialog.locator('.inst-item');
  await expect(rows).toHaveCount(3);
  await expect(rows.first()).toContainText('1.2.0');
  await expect(rows.nth(1)).toContainText('2.0.0-beta');
  await expect(rows.last()).toContainText('1.0.0');
  await expect(rows.first()).toContainText('Обязательных зависимостей: 1');
  await expect(rows.first()).toContainText('25.12.2026');

  await button(dialog, 'Бета').click();
  await expect(rows).toHaveCount(1);
  await expect(rows.first()).toContainText('2.0.0-beta');
  await dialog.getByLabel('Поиск по версиям').fill('old');
  await expect(dialog).toContainText('Нет версий под выбранный поиск или канал');
  await button(dialog, 'Все').click();
  await dialog.getByLabel('Поиск по версиям').fill('release.jar');
  await expect(rows).toHaveCount(1);
  await expect(rows.first()).toContainText('1.2.0');
});

test('typing waits for a pause; Enter flushes once, and clearing the text searches again', async ({ page }) => {
  await page.clock.install({ time: new Date('2026-01-01T00:00Z') });
  await open(page);
  await expect(cards(page)).toHaveCount(24);
  await page.clock.pauseAt(new Date('2026-01-01T00:05Z'));
  const q = page.getByLabel('Поиск в каталоге');
  const initial = (await calls(page, 'search_catalog')).length;
  await button(page, 'Страница 2').click();
  await q.fill('fa'); await page.clock.runFor(150);
  await q.fill(' fabric '); await page.clock.runFor(150);
  expect(await calls(page, 'search_catalog')).toHaveLength(initial + 1);
  await page.clock.runFor(200);
  expect(await lastSearch(page)).toMatchObject({ query: 'fabric', offset: 0 });
  await q.fill('fabric api'); await q.press('Enter');
  expect(await lastSearch(page)).toMatchObject({ query: 'fabric api' });
  await page.clock.runFor(500);
  expect(await calls(page, 'search_catalog')).toHaveLength(initial + 3);
  await q.fill(''); await page.clock.runFor(400);
  expect(await lastSearch(page)).toMatchObject({ query: '', offset: 0 });
});

test('changing page size resets to page one; last CurseForge page is truncated at the provider limit and shows the accessible count', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = ({ boot, handlers, hit }) => {
    boot.hasEmbeddedCfKey = true;
    handlers.search_catalog = ({ offset, limit }) => ({ totalHits: 12_345, hits: Array.from({ length: limit }, (_, i) => hit(`Project ${offset + i + 1}`)) });
  }; });
  await open(page); await catalogChoice(page, 'CurseForge');
  await expect(page.locator('.results-bar .found')).toHaveText(/Найдено:\s*10\s?000/);
  await expect(size(page)).toHaveValue('24');
  await button(page, 'Страница 417').click();
  await expect(cards(page)).toHaveCount(16);
  expect(await lastSearch(page)).toMatchObject({ offset: 9984, limit: 16 });
  await size(page).selectOption('48');
  await expect(cards(page)).toHaveCount(48);
  expect(await lastSearch(page)).toMatchObject({ offset: 0, limit: 48 });
  await expect(button(page, 'Страница 1')).toHaveAttribute('aria-current', 'page');
  await button(page, 'Страница 209').click();
  await expect(cards(page).last()).toContainText('Project 10000');
  await expect(button(page, 'Вперёд')).toBeDisabled();
  await expect(page.getByText(/CurseForge показывает первые/)).toBeVisible();
  await size(page).selectOption('12');
  expect(await lastSearch(page)).toMatchObject({ offset: 0, limit: 12 });
  // The provider removes projects between page requests; return to the real last page.
  await page.evaluate(() => { window.fixture.handlers.search_catalog = ({ offset }) => ({ totalHits: 13, hits: offset === 12 ? [window.fixture.hit('Remaining project')] : [] }); });
  await button(page, 'Страница 834').click();
  await expect(cards(page)).toHaveText(/Remaining project/);
  await expect(page.locator('.results-bar .found')).toHaveText(/Найдено:\s*13/);
  await expect(button(page, 'Страница 2')).toHaveAttribute('aria-current', 'page');
  await expect(button(page, 'Вперёд')).toBeDisabled();
});

test('late topics and category errors do not contaminate other sources or block browsing and retry', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = ({ boot, hold }) => { boot.hasEmbeddedCfKey = true; hold('list_catalog_categories'); }; });
  await open(page); await catalogChoice(page, 'CurseForge');
  await page.evaluate(() => {
    const [mr, cf] = window.fixture.pending.list_catalog_categories;
    cf.reject('categories offline'); mr.resolve([{ id: 'magic', name: 'wrong source' }]);
  });
  await openCategories(page);
  await expect(picker(page).getByRole('alert')).toContainText('categories offline');
  await expect(cards(page)).toHaveCount(24);
  await expect(button(page, 'wrong source')).toHaveCount(0);
  await button(picker(page), 'Повторить загрузку категорий').click();
  await page.evaluate(() => window.fixture.pending.list_catalog_categories[2].resolve([{ id: '123', name: 'CF topic' }]));
  await button(picker(page), 'CF topic').click();
  await catalogChoice(page, 'Modrinth');
  await expect(cards(page)).toHaveCount(24);
  expect(await lastSearch(page)).toMatchObject({ source: 'modrinth', category: null });
  await expect(categoryTrigger(page)).toContainText('Категории');
  expect((await calls(page, 'search_catalog')).filter(c => c.source === 'modrinth' && c.category !== null)).toEqual([]);
});

test('rail search uses the selected server; packs start unrestricted and manual pack filters reach file selection', async ({ page }) => {
  await start(page); await nav(page, 'Серверы');
  await page.locator('.side-item').filter({ hasText: 'Paper QA' }).click();
  await catalogNav(page);
  expect(await lastSearch(page)).toMatchObject({ projectType: 'plugin', mcVersion: '1.21.1', loader: 'paper' });
  const loader = page.getByLabel('Загрузчик', { exact: true }), mc = page.getByLabel('Версия Minecraft');
  await openCatalogControls(page); await selectCatalogFilter(loader, ''); await openCatalogControls(page); await selectCatalogFilter(mc, '');
  await tickServers(page);
  await expect(mc).toHaveAttribute('data-value', '');
  await catalogChoice(page, 'Сборки');
  expect(await lastSearch(page)).toMatchObject({ projectType: 'modpack', mcVersion: null, loader: null });
  await openCatalogControls(page); await selectCatalogFilter(loader, 'quilt'); await openCatalogControls(page); await selectCatalogFilter(mc, '1.20.1');
  await button(cards(page).first(), 'Версии').click();
  expect((await calls(page, 'get_catalog_versions')).at(-1)).toMatchObject({ projectType: 'modpack', loader: 'quilt', mcVersion: '1.20.1' });
  await page.keyboard.press('Escape');
  await catalogChoice(page, 'Плагины');
  expect(await lastSearch(page)).toMatchObject({ projectType: 'plugin', mcVersion: '1.21.1', loader: 'paper' });
  await catalogChoice(page, 'Сборки');
  await expect(mc).toHaveAttribute('data-value', ''); await expect(loader).toHaveAttribute('data-value', '');
});

test('narrow picker is searchable, restores focus and shows the chosen topic; both layouts keep project info and install actions', async ({ page }) => {
  await page.setViewportSize({ width: 640, height: 427 });
  await page.addInitScript(() => { window.configureFixture = ({ defaults, handlers, hit }) => {
    defaults.list_catalog_categories = Array.from({ length: 90 }, (_, i) => ({ id: `topic-${i}`, name: `Extra theme ${i}` }));
    handlers.search_catalog = () => ({ totalHits: 1, hits: [{ ...hit('Test project'), categories: ['technology', 'fabric'] }] });
    handlers.install_catalog_item = () => ({ installedFiles: ['versioned.jar'], skippedWarnings: [] });
  }; });
  await open(page);
  const dialog = page.getByRole('dialog'), trigger = categoryTrigger(page), topics = picker(page);
  await expect(button(page, 'Список')).toHaveAttribute('aria-pressed', 'true');
  await trigger.click();
  await expect(topics).toBeVisible();
  await topics.getByLabel('Найти категорию').fill('89');
  await button(topics, 'Extra theme 89').click();
  await expect(topics).toBeHidden();
  await expect(trigger).toContainText('Категории: Extra theme 89');
  await expect(trigger).toBeFocused();
  expect(await lastSearch(page)).toMatchObject({ category: 'topic-89' });
  const before = (await calls(page, 'search_catalog')).length;
  for (const mode of ['Список', 'Плитки']) {
    await button(page, mode).click();
    const card = cards(page).first();
    await expect(card.getByRole('heading', { name: 'Test project' })).toBeVisible();
    for (const text of ['QA', 'Fixture', 'Технологии', 'Fabric']) await expect(card.getByText(text, { exact: true })).toBeVisible();
    await expect(button(card, 'Установить')).toBeEnabled();
    await button(card, 'Версии').click();
    if (mode === 'Список') await page.keyboard.press('Escape');
    else await button(dialog, 'Выбрать').click();
  }
  expect(await calls(page, 'search_catalog')).toHaveLength(before);
  expect((await calls(page, 'install_catalog_item')).at(-1)).toMatchObject({ targetKind: 'instance', versionId: 'v-Test project' });
  await expect(page.getByRole('region', { name: 'Загрузки' })).toContainText('versioned.jar');
  expect(await page.locator('.catalog-view').evaluate(e => e.scrollWidth <= e.clientWidth + 1)).toBe(true);
});

test('catalog starts compact: one source/type menu, filters on demand, and live search without a button', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = f => { f.boot.hasEmbeddedCfKey = true; }; });
  await start(page); await nav(page, 'Каталог');
  const choice = page.getByLabel('Источник и тип контента');
  const filters = page.getByLabel('Фильтры каталога');
  await expect(choice.locator('summary')).toContainText('Modrinth · Моды');
  await expect(button(choice, 'CurseForge')).toBeHidden();
  await expect(filters.getByLabel('Сортировка')).toBeHidden();
  await expect(button(page, 'Найти')).toHaveCount(0);
  await expect(page.getByText('Куда устанавливать')).toHaveCount(0);
  await expect(page.getByText('Выбранная цель')).toHaveCount(0);
  await expect(page.getByLabel('Профиль или сервер для установки')).toBeVisible();
  await expect(page.locator('.results-bar')).toContainText('Найдено: 26');
  await expect(page.locator('.results-bar')).toContainText('Установка: Профиль «Fabric SMP 1.21.4»');
  await expect(page.locator('.results-bar .filter-chip')).toHaveText(['Fabric', 'Minecraft 1.21.4', 'По загрузкам']);
  await choice.locator('summary').click();
  await button(choice, 'CurseForge').click();
  await choice.locator('summary').click();
  await button(choice, 'Сборки').click();
  await expect(choice.locator('summary')).toContainText('CurseForge · Сборки');
  await expect(page.locator('.results-bar')).toContainText('Установка: Новый профиль');
  await filters.locator('summary').click();
  await selectCatalogFilter(filters.getByLabel('Сортировка'), 'newest');
  await selectCatalogFilter(filters.getByLabel('Версия Minecraft'), '1.20.1');
  await expect.poll(() => lastSearch(page)).toMatchObject({ source: 'curseforge', projectType: 'modpack', sort: 'newest', mcVersion: '1.20.1' });
  await expect(page.locator('.results-bar .filter-chip')).toHaveText(['Minecraft 1.20.1', 'Новые']);
  await filters.locator('summary').click();
  await page.getByLabel('Поиск в каталоге').fill('Sodium');
  await expect.poll(() => lastSearch(page)).toMatchObject({ source: 'curseforge', projectType: 'modpack', query: 'Sodium', sort: 'newest', mcVersion: '1.20.1' });
});

test('results bar shows target and active filters from state; reset restores defaults and hides empty downloads', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = ({ defaults }) => {
    defaults.list_catalog_categories = [{ id: 'magic', name: 'magic' }];
  }; });
  await open(page);
  const bar = page.locator('.results-bar');
  const downloads = page.getByRole('region', { name: 'Загрузки' });
  const filterCount = page.locator('.filter-menu .filter-count');
  await expect(downloads).toHaveCount(0);
  await expect(bar).toContainText('Установка: Профиль «Fabric SMP 1.21.4»');
  await expect(bar.locator('.filter-chip')).toHaveText(['Fabric', 'Minecraft 1.21.4', 'По загрузкам']);
  await expect(filterCount).toHaveText('3');
  await expect(button(bar, 'Сбросить фильтры')).toHaveCount(0);

  await page.getByLabel('Профиль или сервер для установки').selectOption('forge');
  await expect(bar).toContainText('Установка: Профиль «Forge QA»');
  await expect(bar.locator('.filter-chip')).toHaveText(['Forge', 'Minecraft 1.20.1', 'По загрузкам']);

  await openCatalogControls(page); await selectCatalogFilter(page.getByLabel('Загрузчик', { exact: true }), '');
  await openCatalogControls(page); await selectCatalogFilter(page.getByLabel('Версия Minecraft'), '');
  await openCatalogControls(page); await selectCatalogFilter(page.getByLabel('Сортировка'), 'updated');
  await openCategories(page); await button(picker(page), 'Магия').click();
  await expect(bar.locator('.filter-chip')).toHaveText(['Магия', 'Недавно обновлены']);
  await expect(filterCount).toHaveText('2');
  await button(bar, 'Сбросить фильтры').click();
  await expect.poll(() => lastSearch(page)).toMatchObject({ loader: 'forge', mcVersion: '1.20.1', sort: 'downloads', category: null, offset: 0 });
  await expect(bar.locator('.filter-chip')).toHaveText(['Forge', 'Minecraft 1.20.1', 'По загрузкам']);
  await expect(categoryTrigger(page)).toContainText('Категории');
  await expect(button(bar, 'Сбросить фильтры')).toHaveCount(0);
});

for (const width of [960, 640]) {
  test(`catalog menus open downwards without expanding the toolbar at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 640 });
    await start(page); await nav(page, 'Каталог');
    const menu = page.getByLabel('Источник и тип контента');
    const trigger = menu.locator('summary'), popup = menu.locator('.catalog-menu-content');
    const search = page.getByLabel('Поиск в каталоге');
    const before = await search.boundingBox();
    const filterTrigger = page.getByLabel('Фильтры каталога').locator('summary');
    const sourceBox = await trigger.boundingBox(), filterBox = await filterTrigger.boundingBox();
    expect(Math.abs(sourceBox.y - filterBox.y)).toBeLessThanOrEqual(1);
    expect(filterBox.x - (sourceBox.x + sourceBox.width)).toBeGreaterThanOrEqual(0);
    expect(filterBox.x - (sourceBox.x + sourceBox.width)).toBeLessThanOrEqual(12);
    expect(before.y).toBeGreaterThanOrEqual(filterBox.y + filterBox.height);
    await trigger.focus(); await page.keyboard.press('Enter');
    await expect(popup).toBeVisible();
    await expect(popup).toHaveCSS('transform', 'none');
    const a = await trigger.boundingBox(), b = await popup.boundingBox(), after = await search.boundingBox();
    expect(Math.abs(a.width - b.width)).toBeLessThanOrEqual(1);
    expect(b.y).toBeGreaterThanOrEqual(a.y + a.height - 3);
    expect(b.x).toBeGreaterThanOrEqual(0); expect(b.x + b.width).toBeLessThanOrEqual(width);
    expect(after.y).toBe(before.y);
    await expect(popup).toHaveCSS('animation-name', /menu-open/);
    await button(menu, 'Шейдеры').click();
    await expect(popup).toBeHidden(); await expect(trigger).toContainText('Шейдеры');
    await trigger.click(); await button(menu, 'Сборки').focus(); await page.keyboard.press('Escape');
    await expect(popup).toBeHidden(); await expect(trigger).toBeFocused();
    const filters = page.getByLabel('Фильтры каталога');
    await filters.locator('summary').click();
    await expect(filters.locator('.search-filters')).toHaveCSS('transform', 'none');
    const f = await filters.locator('.search-filters').boundingBox(), t = await filters.locator('summary').boundingBox();
    expect(Math.abs(f.width - t.width)).toBeLessThanOrEqual(1);
    expect(f.x).toBeGreaterThanOrEqual(0); expect(f.x + f.width).toBeLessThanOrEqual(width);
    await search.click({ position: { x: 5, y: 10 } }); await expect(filters.locator('.search-filters')).toBeHidden();
  });
}

for (const width of [960, 640]) {
  test(`category dropdown stays compact, scrollable and keyboard accessible at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 640 });
    await page.addInitScript(() => { window.configureFixture = ({ defaults }) => {
      defaults.list_catalog_categories = Array.from({ length: 90 }, (_, i) => ({ id: `category-${i}`, name: `Category ${i}` }));
    }; });
    await start(page); await nav(page, 'Каталог');
    const menu = page.getByLabel('Категории каталога'), trigger = menu.locator('summary');
    const search = page.getByLabel('Поиск в каталоге'), before = await search.boundingBox();
    await trigger.focus(); await page.keyboard.press('Enter');
    const popup = picker(page); await expect(popup).toBeVisible();
    await expect(popup).toHaveCSS('transform', 'none');
    const t = await trigger.boundingBox(), p = await popup.boundingBox(), after = await search.boundingBox();
    expect(Math.abs(t.width - p.width)).toBeLessThanOrEqual(1);
    expect(p.y).toBeGreaterThanOrEqual(t.y + t.height - 3);
    expect(p.x).toBeGreaterThanOrEqual(0); expect(p.x + p.width).toBeLessThanOrEqual(width);
    expect(after.y).toBe(before.y);
    const topicsList = popup.locator('.topics');
    expect(await topicsList.evaluate(el => el.scrollHeight > el.clientHeight)).toBe(true);
    await topicsList.hover(); await page.mouse.wheel(0, 450);
    await expect.poll(() => topicsList.evaluate(el => el.scrollTop)).toBeGreaterThan(0);
    await popup.getByLabel('Найти категорию').fill('89');
    await button(popup, 'Category 89').click();
    await expect(popup).toBeHidden(); await expect(trigger).toContainText('Category 89');
    await expect(trigger).toBeFocused();
    expect(await lastSearch(page)).toMatchObject({ category: 'category-89' });
    await trigger.click(); await popup.getByLabel('Найти категорию').focus(); await page.keyboard.press('Escape');
    await expect(popup).toBeHidden(); await expect(trigger).toBeFocused();
  });
}

test('filter options use themed buttons, support wheel scrolling and Escape', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = ({ defaults }) => {
    defaults.list_mc_versions = Array.from({ length: 80 }, (_, i) => ({ id: `1.${i}.1`, kind: 'release' }));
  }; });
  await start(page); await nav(page, 'Каталог'); await openCatalogControls(page);
  const version = page.getByLabel('Версия Minecraft');
  await version.click();
  await expect(version).toHaveAttribute('aria-expanded', 'true');
  const options = version.locator('..').locator('.filter-options');
  await expect(options.locator('[aria-pressed="true"]')).toHaveCount(1);
  await options.hover(); await page.mouse.wheel(0, 250);
  expect(await options.evaluate(el => el.scrollHeight > el.clientHeight)).toBe(true);
  await expect.poll(() => options.evaluate(el => el.scrollTop)).toBeGreaterThan(0);
  await page.keyboard.press('Escape');
  await expect(version).toBeFocused(); await expect(version).toHaveAttribute('aria-expanded', 'false');
  await expect(page.getByLabel('Фильтры каталога').locator('.search-filters')).toBeVisible();
});
