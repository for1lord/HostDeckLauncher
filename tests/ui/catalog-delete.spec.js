import { test, expect, start, catalogNav, calls } from './helpers.js';

test('catalog delete needs two clicks and targets only the exact project file', async ({ page }) => {
  await page.addInitScript(() => {
    window.configureFixture = f => {
      f.defaults.list_installed_content_cmd = [
        { file: 'exact.jar', sizeBytes: 42, enabled: true, source: 'modrinth', projectId: 'Project 1', sha1: 'a'.repeat(40) },
        { file: 'other.jar', sizeBytes: 42, enabled: true, source: 'curseforge', projectId: 'Project 2', sha1: 'b'.repeat(40) },
      ];
      f.handlers.delete_catalog_file_cmd = ({ file }) => { f.defaults.list_installed_content_cmd = f.defaults.list_installed_content_cmd.filter(row => row.file !== file); };
    };
  });
  await start(page); await catalogNav(page);
  const card = page.locator('.catalog-grid .mod-card').first();
  await expect(card.getByRole('button', { name: 'Удалить Project 1' })).toBeVisible();
  await card.getByRole('button', { name: 'Удалить Project 1' }).click();
  expect(await calls(page, 'delete_catalog_file_cmd')).toEqual([]);
  await card.getByRole('button', { name: 'Подтвердить удаление Project 1' }).click();
  expect(await calls(page, 'delete_catalog_file_cmd')).toEqual([expect.objectContaining({ file: 'exact.jar', hash: 'a'.repeat(40), source: 'modrinth', projectId: 'Project 1', projectType: 'mod' })]);
  await expect(card.getByRole('button', { name: 'Удалить Project 1' })).toHaveCount(0);
  await expect(page.locator('.catalog-grid .mod-card').nth(1).getByRole('button', { name: 'Удалить Project 2' })).toHaveCount(0);
});
