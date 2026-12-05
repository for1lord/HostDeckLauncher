import { test, expect, start, nav, calls, button } from './helpers.js';

const card = (page, n) => page.getByRole('article', { name: `Project ${n}`, exact: true });
const panel = page => page.getByRole('region', { name: 'Загрузки' });
const queued = page => panel(page).locator('li[data-state="queued"] strong');

test('FIFO survives leaving the catalog; pinned server/version, failure, cancellation and late progress are independent', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = f => { f.hold('install_catalog_item'); }; });
  await start(page); await nav(page, 'Каталог');
  await button(card(page, 1), 'Установить').click();
  await button(card(page, 2), 'Установить').click();
  await expect(button(card(page, 2), 'В очереди')).toBeDisabled();
  await button(page, 'На сервер').click();
  await button(card(page, 3), 'Версии').click(); await button(page, 'Выбрать').click();
  await button(card(page, 4), 'Установить').click();
  await expect(queued(page)).toHaveText(['Project 2', 'Project 3 · 1.0', 'Project 4']);
  expect(await calls(page, 'install_catalog_item')).toHaveLength(1);
  await button(panel(page), 'Убрать из очереди: Project 2').click();
  await nav(page, 'Миры');
  await page.evaluate(() => window.fixture.pending.install_catalog_item[0].reject('offline'));
  await expect.poll(async () => (await calls(page, 'install_catalog_item')).length).toBe(2);
  expect((await calls(page, 'install_catalog_item'))[1]).toMatchObject({ source: 'modrinth', projectId: 'Project 3', versionId: 'v-Project 3', targetKind: 'server', targetId: '1', loader: 'fabric', mcVersion: '1.21.4' });
  await nav(page, 'Каталог');
  await expect(panel(page)).toContainText('offline');
  await button(panel(page), 'Очистить завершённые загрузки').click();
  await expect(panel(page).getByRole('listitem')).toHaveCount(2);
  await page.evaluate(() => {
    const [old, current] = window.fixture.pending.install_catalog_item;
    old.progress({ kind: 'dependency', project: 'obsolete' });
    current.progress({ kind: 'dependency', project: 'current-lib' });
  });
  await expect(panel(page)).toContainText('current-lib'); await expect(panel(page)).not.toContainText('obsolete');
  await page.evaluate(() => window.fixture.pending.install_catalog_item[1].resolve({ installedFiles: ['3.jar'], skippedWarnings: [] }));
  await expect.poll(async () => (await calls(page, 'install_catalog_item')).map(c => c.projectId)).toEqual(['Project 1', 'Project 3', 'Project 4']);
  await page.evaluate(() => window.fixture.pending.install_catalog_item[2].resolve({ installedFiles: ['4.jar'], skippedWarnings: [] }));
  await expect(panel(page).locator('[data-state="installed"]')).toHaveCount(2);
});

test('more than ten live jobs are not evicted by the history limit, and a full reload starts a new session', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = f => f.hold('install_catalog_item'); });
  await start(page); await nav(page, 'Каталог');
  for (let n = 1; n <= 13; n++) await button(card(page, n), 'Установить').click();
  await expect(queued(page)).toHaveCount(12);
  await expect(queued(page).last()).toHaveText('Project 13');
  await expect(button(panel(page), 'Очистить завершённые загрузки')).toHaveCount(0);
  expect(await calls(page, 'install_catalog_item')).toHaveLength(1);
  await page.reload(); await nav(page, 'Каталог');
  await expect(panel(page)).toContainText('Загрузок пока нет');
  expect(await calls(page, 'install_catalog_item')).toHaveLength(0);
});
