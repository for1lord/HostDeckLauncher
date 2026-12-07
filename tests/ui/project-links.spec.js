import { catalogNav, openCatalogControls, openCatalogMenu, catalogChoice, test, expect, start, nav, button, calls } from './helpers.js';

test('right-click copies the provider project page in both layouts and the reader, without installing or navigating', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = f => {
    f.boot.hasEmbeddedCfKey = true;
    Object.defineProperty(navigator, 'clipboard', { value: { writeText: async text => { window.copied = text; } } });
    f.handlers.search_catalog = ({ source, projectType }) => ({ totalHits: 1,
      hits: [{ ...f.hit('Cobblemon Delta', projectType), projectId: source === 'modrinth' ? 'Abc123' : '1234', slug: 'cobblemon-delta' }] });
  }; });
  await start(page); await catalogNav(page);
  const title = button(page, 'Cobblemon Delta');
  await title.click({ button: 'right' });
  await expect.poll(() => page.evaluate(() => window.copied)).toBe('https://modrinth.com/mod/cobblemon-delta');
  await expect(page.locator('.project-page')).toHaveCount(0);
  await catalogChoice(page, 'CurseForge'); await button(page, 'Плитки').click(); await catalogChoice(page, 'Сборки');
  await title.click({ button: 'right' });
  await expect.poll(() => page.evaluate(() => window.copied)).toBe('https://www.curseforge.com/minecraft/modpacks/cobblemon-delta');
  expect(await calls(page, 'get_catalog_description')).toEqual([]);
  await title.click();
  const heading = page.getByRole('heading', { level: 1, name: 'Cobblemon Delta' });
  await page.evaluate(() => { window.copied = ''; }); await heading.click({ button: 'right' });
  await expect.poll(() => page.evaluate(() => window.copied)).toBe('https://www.curseforge.com/minecraft/modpacks/cobblemon-delta');
  expect(await calls(page, 'install_catalog_item')).toEqual([]);
  expect(await calls(page, 'open_external_target')).toEqual([]);
});

test('installed titles copy tracked IDs or resolve an exact file hash; unknown files do not overwrite the clipboard', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = f => {
    Object.defineProperty(navigator, 'clipboard', { value: { writeText: async text => { window.copied = text; } } });
    f.defaults.list_installed_content_cmd = [{ projectId: '421', source: 'curseforge', title: 'CF', file: 'cf.jar' },
      { file: 'import.jar', sha1: 'a'.repeat(40) }, { file: 'local.jar' }].map(m => ({ enabled: true, sizeBytes: 200, ...m }));
    f.defaults.find_modrinth_project_by_hash = 'Abc123';
  }; });
  await start(page); await button(page, /Контент \(/).click();
  await page.getByLabel('Выбрать cf.jar').check(); await button(page, 'CF').click({ button: 'right' });
  await expect.poll(() => page.evaluate(() => window.copied)).toBe('https://www.curseforge.com/projects/421');
  await button(page, 'import.jar').click({ button: 'right' });
  await expect.poll(() => page.evaluate(() => window.copied)).toBe('https://modrinth.com/mod/Abc123');
  await button(page, 'local.jar').click({ button: 'right' });
  await expect(page.locator('.toast-wrap')).toContainText('не найдена страница проекта');
  expect(await page.evaluate(() => window.copied)).toBe('https://modrinth.com/mod/Abc123');
  expect(await calls(page, 'find_modrinth_project_by_hash')).toEqual([{ sha1: 'a'.repeat(40) }]);
  await expect(page.getByLabel('Выбрать cf.jar')).toBeChecked();
  expect(await calls(page, 'get_catalog_description')).toEqual([]);
});

test('the clipboard accepts an async exact-hash match, but a lookup miss keeps its previous text', async ({ page, context }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  await page.addInitScript(() => { window.configureFixture = f => {
    f.defaults.list_installed_content_cmd = ['a', 'b'].map(key => ({ file: `${key}.jar`, enabled: true, sizeBytes: 100, sha1: key.repeat(40) }));
    f.handlers.find_modrinth_project_by_hash = async ({ sha1 }) => sha1.startsWith('a') ? 'Resolved' : null;
  }; });
  await start(page); await button(page, /Контент \(/).click();
  await button(page, 'a.jar').click({ button: 'right' });
  const read = () => page.evaluate(() => navigator.clipboard.readText());
  await expect.poll(read).toBe('https://modrinth.com/mod/Resolved');
  await button(page, 'b.jar').click({ button: 'right' });
  await expect(page.locator('.toast-wrap')).toContainText('не найдена страница проекта');
  expect(await read()).toBe('https://modrinth.com/mod/Resolved');
});
