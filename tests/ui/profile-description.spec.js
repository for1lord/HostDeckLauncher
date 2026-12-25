import { test, expect, start, button, calls } from './helpers.js';

const openContent = async page => { await start(page); await button(page, /Контент \(/).click(); };
const back = page => button(page, 'Назад к контенту профиля');
const body = page => page.getByRole('region', { name: 'Описание проекта', exact: true });
const descriptions = page => calls(page, 'get_catalog_description');

test('installed icon and title open the author page; Back restores the filtered list, selection, focus and scroll', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = ({ defaults }) => {
    defaults.list_installed_content_cmd = Array.from({ length: 45 }, (_, i) => ({
      file: `mod-${i}.jar`, title: `Pack entry ${i}`, projectId: `p${i}`, enabled: true, sizeBytes: 20480,
    }));
    defaults.list_installed_content_cmd.push({ file: 'local-only.jar', enabled: true, sizeBytes: 3 },
      { file: 'renamed.jar.disabled', title: 'Pack entry MR', enabled: false, sizeBytes: 300,
        iconData: '/src-tauri/icons/icon.png', source: 'modrinth', projectId: '12345678', versionNumber: '2.1', sha1: '1'.repeat(40) },
      { file: 'other.jar', title: 'Pack entry CF', enabled: true, sizeBytes: 500,
        projectId: '98765', versionId: '1234' }); // pre-provider metadata
  }; });
  await openContent(page);
  const filter = page.getByPlaceholder('Фильтр по названию или .jar...');
  await filter.fill('Pack entry');
  const check = page.getByLabel('Выбрать renamed.jar.disabled');
  await check.check();
  const list = page.locator('.view-scroll');
  const scroll = () => list.evaluate(el => el.scrollTop);
  expect(await descriptions(page)).toEqual([]);
  for (const [source, projectId, title, icon] of [
    ['modrinth', '12345678', 'Pack entry MR', true], ['curseforge', '98765', 'Pack entry CF', false],
  ]) {
    const opener = button(page, icon ? `Открыть описание: ${title}` : title);
    await opener.scrollIntoViewIfNeeded();
    const before = await scroll();
    expect(before).toBeGreaterThan(0);
    if (icon) await opener.locator('img').click(); else await opener.press('Enter');
    await expect(page.getByRole('heading', { level: 1, name: title })).toBeVisible();
    await expect(body(page).getByRole('heading', { name: `About ${projectId}` })).toBeVisible();
    expect((await descriptions(page)).at(-1)).toEqual({ source, projectId });
    await expect(page.locator('.project-page')).toContainText('Профиль: Fabric SMP 1.21.4');
    if (icon) await expect(page.locator('.project-page')).toContainText('Отключён · 2.1');
    await expect(list).toBeHidden(); await expect(back(page)).toBeFocused();
    await back(page).press('Enter');
    await expect(opener).toBeFocused(); await expect(check).toBeChecked();
    await expect(filter).toHaveValue('Pack entry');
    expect(Math.abs(await scroll() - before)).toBeLessThanOrEqual(1);
  }
  for (const cmd of ['search_catalog', 'install_catalog_item', 'get_catalog_versions', 'set_mod_side_override_cmd', 'toggle_content_cmd', 'delete_content_cmd', 'open_external_target']) {
    expect(await calls(page, cmd)).toEqual([]);
  }
});

test('untracked pack entries use only their exact SHA-1 on demand, with separate missing, empty and offline states', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = ({ defaults, hold }) => {
    defaults.list_installed_content_cmd = [
      { file: 'imported.jar', slug: 'not-a-project-id', sha1: 'a'.repeat(40) },
      { file: 'unpublished.jar.disabled', sha1: 'b'.repeat(40) }, { file: 'unreadable.jar' },
    ].map(item => ({ ...item, sizeBytes: 50, enabled: !item.file.endsWith('.disabled') }));
    hold('get_catalog_description');
  }; });
  await openContent(page);
  // A file with neither a tracked ID nor a hash must not initiate a search/request.
  await button(page, 'unreadable.jar').click(); await expect(body(page)).toContainText('не найден проект');
  expect(await descriptions(page)).toEqual([]); await back(page).click();
  await button(page, 'imported.jar').click();
  await expect(body(page).getByRole('status')).toContainText('Загрузка');
  expect(await descriptions(page)).toEqual([{ source: 'modrinth', sha1: 'a'.repeat(40) }]);
  await page.evaluate(() => window.fixture.pending.get_catalog_description[0].reject('offline'));
  await expect(body(page).getByRole('alert')).toContainText('offline');
  await button(body(page), 'Повторить').click();
  await page.evaluate(() => window.fixture.pending.get_catalog_description[1].resolve('## Imported guide'));
  await expect(body(page).getByRole('heading', { name: 'Imported guide' })).toBeVisible();
  await back(page).click(); await button(page, 'Открыть описание: unpublished.jar.disabled').click();
  await page.evaluate(() => window.fixture.pending.get_catalog_description[2].resolve(null));
  await expect(body(page)).toContainText('не найден проект');
  expect((await descriptions(page)).at(-1)).toEqual({ source: 'modrinth', sha1: 'b'.repeat(40) });
  await back(page).click(); await button(page, 'imported.jar').click();
  await page.evaluate(() => window.fixture.pending.get_catalog_description[3].resolve(''));
  await expect(body(page)).toContainText('Автор пока не добавил подробное описание');
  expect(await calls(page, 'search_catalog')).toEqual([]);
});

test('switching profiles while reading drops the old description and keeps row actions separate on return', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = ({ handlers, defaults, hold }) => {
    handlers.list_installed_content_cmd = ({ targetId }) => [{ file: 'shared.jar', title: targetId === 'forge' ? 'New mod' : 'Old mod',
      projectId: targetId === 'forge' ? 'NewId' : 'OldId', enabled: true, sizeBytes: 20 }];
    defaults.set_mod_side_override_cmd = null; defaults.toggle_content_cmd = false; defaults.delete_content_cmd = null;
    hold('get_catalog_description');
  }; });
  await openContent(page); await button(page, 'Old mod').click();
  await page.locator('.side-item').filter({ hasText: 'Forge QA' }).click();
  await expect(back(page)).toHaveCount(0);
  await button(page, 'New mod').click();
  await page.evaluate(() => {
    const [old, current] = window.fixture.pending.get_catalog_description;
    current.resolve('## New guide'); old.resolve('## Obsolete guide');
  });
  await expect(body(page).getByRole('heading', { name: 'New guide' })).toBeVisible();
  await expect(page.locator('.project-page')).toContainText('Профиль: Forge QA');
  await expect(page.getByText('Obsolete guide')).toHaveCount(0);
  await back(page).click();
  const row = page.locator('.inst-item').filter({ has: button(page, 'New mod') });
  await button(row, 'Клиент').click();
  await button(row, 'Действия с New mod').click(); await button(row, 'Отключить').click();
  await button(row, 'Действия с New mod').click(); await button(row, 'Удалить').click();
  for (const cmd of ['set_mod_side_override_cmd', 'toggle_content_cmd', 'delete_content_cmd']) {
    expect(await calls(page, cmd)).toEqual([expect.objectContaining({ targetId: 'forge', file: 'shared.jar' })]);
  }
  expect(await descriptions(page)).toEqual([{ source: 'modrinth', projectId: 'OldId' }, { source: 'modrinth', projectId: 'NewId' }]);
});
