import { selectCatalogFilter, catalogNav, openCatalogControls, openCatalogMenu, catalogChoice, test, expect, button, nav, start, calls } from './helpers.js';

const open = async (page) => { await start(page); await catalogNav(page); };
const card = (page, name) => page.getByRole('article', { name, exact: true });
const back = (page) => button(page, 'Назад к результатам');
const body = (page) => page.getByRole('region', { name: 'Описание проекта', exact: true });
const descriptionCalls = (page) => calls(page, 'get_catalog_description');
const tabs = ['Моды', 'Плагины', 'Сборки', 'Шейдеры', 'Ресурспаки', 'Датапаки'];

for (const [source, brand] of [['modrinth', 'Modrinth'], ['curseforge', 'CurseForge']]) {
  test(`${brand}: the icon and title open an in-launcher author page across all six tabs`, async ({ page }) => {
    await page.addInitScript(() => { window.configureFixture = ({ boot, handlers, hit }) => {
      boot.hasEmbeddedCfKey = true;
      handlers.search_catalog = ({ projectType, source }) => {
        const i = ['mod', 'plugin', 'modpack', 'shader', 'resourcepack', 'datapack'].indexOf(projectType);
        return { totalHits: 1, hits: [{ ...hit(`Pack ${i}`, projectType), slug: 'not-the-project-id',
          projectId: source === 'modrinth' ? `Abc${i}` : String(700 + i), iconUrl: i % 2 ? null : '/src-tauri/icons/icon.png' }] };
      };
      handlers.get_catalog_description = ({ source, projectId }) => source === 'modrinth'
        ? `## Author notes\n\n- Full **${projectId}** documentation.`
        : `<h2>Author notes</h2><ul><li>Full <strong>${projectId}</strong> documentation.</li></ul>`;
    }; });
    await open(page); await catalogChoice(page, brand);
    for (const [i, tab] of tabs.entries()) {
      await catalogChoice(page, tab); await button(page, i % 2 ? 'Плитки' : 'Список').click();
      const title = `Pack ${i}`, result = card(page, title), id = source === 'modrinth' ? `Abc${i}` : String(700 + i);
      const opener = button(result, i % 2 ? title : `Открыть описание: ${title}`);
      expect(await descriptionCalls(page)).toHaveLength(i); // no detail prefetch in either layout
      if (i % 2) await opener.press('Enter'); else await opener.locator('img').click();
      await expect(page.getByRole('heading', { level: 1, name: title })).toBeVisible();
      await expect(page.getByRole('region', { name: `Страница проекта: ${title}` }).getByText(`${brand} · ${tab}`, { exact: true })).toBeVisible();
      await expect(body(page).getByRole('heading', { name: 'Author notes' })).toBeVisible();
      await expect(body(page).getByRole('listitem')).toHaveText(`Full ${id} documentation.`);
      await expect(body(page).locator('strong')).toHaveText(id);
      await expect(page.getByRole('dialog')).toHaveCount(0);
      expect((await descriptionCalls(page)).at(-1)).toEqual({ source, projectId: id });
      await expect(back(page)).toBeFocused(); await back(page).press('Enter');
      await expect(opener).toBeFocused();
      await expect(page.locator('.results-bar .found')).toHaveText(/Найдено:\s*1/);
    }
    expect(await calls(page, 'install_catalog_item')).toHaveLength(0);
    expect(await calls(page, 'get_catalog_versions')).toHaveLength(0);
    expect(await calls(page, 'open_external_target')).toHaveLength(0);
  });
}

for (const compact of [false, true]) {
  test(`Back restores the filtered page, focused card and ${compact ? 'compact outer' : 'desktop results'} scroll position`, async ({ page }) => {
    if (compact) await page.setViewportSize({ width: 640, height: 427 });
    await page.addInitScript(() => { window.configureFixture = ({ defaults, handlers, hit }) => {
      defaults.list_catalog_categories = [{ id: 'magic', name: 'magic' }];
      handlers.search_catalog = ({ query, limit, offset }) => ({ totalHits: 96,
        hits: Array.from({ length: limit }, (_, i) => hit(`${query} ${offset + i + 1}`)) });
      handlers.get_catalog_description = () => '## Guide\n\n' + 'Long paragraph.\n\n'.repeat(80);
    }; });
    await open(page);
    await page.locator('.category-menu summary').click();
    await button(page, 'Магия').click();
    await page.getByLabel('Профиль или сервер для установки').selectOption('forge');
    await openCatalogControls(page); await selectCatalogFilter(page.getByLabel('Сортировка'), 'updated');
    const input = page.getByLabel('Поиск в каталоге'); await input.fill('Forest'); await input.press('Enter');
    await page.getByLabel('Проектов на странице').selectOption('12');
    await button(page, compact ? 'Плитки' : 'Список').click();
    await button(page, 'Страница 3').click();
    const title = 'Forest 36';
    const opener = button(card(page, title), compact ? `Открыть описание: ${title}` : title);
    await opener.scrollIntoViewIfNeeded();
    const scroll = () => page.locator(compact ? '.catalog-view' : '.catalog-grid').evaluate(el => el.scrollTop);
    const original = await scroll(), searches = (await calls(page, 'search_catalog')).length;
    expect(original).toBeGreaterThan(0);
    await opener.click(); await expect(body(page).getByRole('heading', { name: 'Guide' })).toBeVisible();
    await page.locator('.project-page .reader').evaluate(el => el.scrollTo(0, el.scrollHeight));
    await expect(back(page)).toBeInViewport(); await back(page).click();
    await expect(opener).toBeFocused(); await expect(opener).toBeInViewport();
    expect(Math.abs((await scroll()) - original)).toBeLessThanOrEqual(1);
    await expect(input).toHaveValue('Forest'); await expect(page.getByLabel('Профиль или сервер для установки')).toHaveValue('forge');
    await expect(page.getByLabel('Сортировка')).toHaveAttribute('data-value', 'updated');
    await expect(page.locator('.category-menu summary')).toContainText('Категории: Магия');
    await expect(button(page, 'Страница 3')).toHaveAttribute('aria-current', 'page');
    await expect(page.getByLabel('Проектов на странице')).toHaveValue('12');
    expect(await calls(page, 'search_catalog')).toHaveLength(searches);
  });
}

test('a delayed or failed description never replaces another project; errors retry and empty descriptions are explicit', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = ({ hold }) => hold('get_catalog_description'); });
  await open(page);
  await button(card(page, 'Project 1'), 'Project 1').click();
  await expect(body(page).getByRole('status')).toContainText('Загрузка');
  await back(page).click(); await button(card(page, 'Project 2'), 'Project 2').click();
  await page.evaluate(() => {
    const [first, second] = window.fixture.pending.get_catalog_description;
    second.reject('offline'); first.resolve('Obsolete guide');
  });
  await expect(body(page).getByRole('alert')).toContainText('offline');
  await expect(page.getByText('Obsolete guide')).toHaveCount(0);
  await button(body(page), 'Повторить').click();
  await page.evaluate(() => window.fixture.pending.get_catalog_description[2].resolve('  '));
  await expect(body(page)).toContainText('Автор пока не добавил подробное описание');
  expect((await descriptionCalls(page)).at(-1)).toEqual({ source: 'modrinth', projectId: 'Project 2' });
  await back(page).click(); await expect(button(card(page, 'Project 2'), 'Project 2')).toBeFocused();
});

test('provider markup is a reading surface, and external documentation opens only on explicit activation', async ({ page }) => {
  await page.route('https://media.example.org/biome.png', r => r.fulfill({ path: 'src-tauri/icons/icon.png', contentType: 'image/png' }));
  await page.addInitScript(() => { window.configureFixture = ({ boot, defaults, handlers }) => {
    boot.hasEmbeddedCfKey = true; defaults.open_external_target = null;
    handlers.get_catalog_description = () => `<p class="author-theme" style="color:red">Getting started</p>
      <input placeholder="Not part of the reader"><a href="notes.txt">Relative note</a>
      <a href="https://example.org/docs"><strong>Read the guide</strong></a><img src="logo.png" alt="Project logo">
      <img src="https://media.example.org/biome.png" alt="Biome preview">`;
  }; });
  await open(page); await catalogChoice(page, 'CurseForge');
  await button(card(page, 'Project 1'), 'Project 1').click();
  const content = body(page);
  await expect(content.getByText('Getting started')).toBeVisible();
  await expect(content.getByText('Relative note', { exact: false })).toBeVisible();
  await expect(content).toContainText('Project logo');
  await expect(content.locator('input, .author-theme, [style], [href], img[src="logo.png"]')).toHaveCount(0);
  await expect(content.getByRole('img', { name: 'Biome preview' })).toBeVisible();
  expect(await calls(page, 'open_external_target')).toHaveLength(0);
  await button(content, 'Read the guide').click();
  expect(await calls(page, 'open_external_target')).toEqual([{ target: 'https://example.org/docs' }]);
  await expect(back(page)).toBeVisible();
});

test('installed projects still open; version selection on the project page uses the same target and download flow', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = ({ defaults, handlers }) => {
    defaults.list_installed_content_cmd = [{ projectId: 'Project 1', file: 'old.jar' }];
    handlers.install_catalog_item = () => ({ installedFiles: ['new.jar'], skippedWarnings: [] });
  }; });
  await open(page); await page.getByLabel('Профиль или сервер для установки').selectOption('forge');
  const result = card(page, 'Project 1');
  await expect(button(result, 'Установлен')).toBeDisabled();
  await button(result, 'Версии').click(); await page.keyboard.press('Escape');
  expect(await descriptionCalls(page)).toHaveLength(0);
  await button(result, 'Открыть описание: Project 1').click();
  const detail = page.getByRole('region', { name: 'Страница проекта: Project 1' });
  await expect(button(detail, 'Установлен')).toBeDisabled();
  await expect(detail).toContainText('Профиль: Forge QA');
  await button(detail, 'Версии').click(); await button(page.getByRole('dialog'), 'Выбрать').click();
  expect((await calls(page, 'install_catalog_item')).at(-1)).toMatchObject({ projectId: 'Project 1', targetId: 'forge', versionId: 'v-Project 1', loader: 'forge' });
  await back(page).click();
  await expect(page.getByRole('region', { name: 'Загрузки' })).toContainText('new.jar');
});
