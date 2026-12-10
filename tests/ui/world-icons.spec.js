import { test, expect, start, nav, button, calls } from './helpers.js';

test('clicking a world avatar changes and resets only that owner’s world', async ({ page }) => {
  await page.addInitScript(() => {
    window.configureFixture = f => {
      const make = (sourceKind, sourceId) => ({ folder: 'world', name: 'world', gameMode: 'Выживание', hardcore: false, sizeMb: 5, sourceKind, sourceId, sourceName: sourceId });
      f.defaults.list_all_worlds_cmd = [make('server', '1'), make('server', '2'), make('instance', 'forge')];
      f.defaults.pick_world_icon = 'image.png';
      f.handlers.set_world_icon_cmd = ({ sourceKind, sourceId, folder, imagePath }) => {
        const world = f.defaults.list_all_worlds_cmd.find(w => w.sourceKind === sourceKind && w.sourceId === sourceId && w.folder === folder);
        world.customIcon = !!imagePath;
        world.iconBase64 = imagePath ? 'data:image/png;base64,iVBORw0KGgo=' : null;
      };
    };
  });
  await start(page); await nav(page, 'Миры');
  const cards = page.getByRole('article', { name: 'world' });
  await button(cards.nth(1), 'Выбрать иконку мира world').click();
  expect(await calls(page, 'set_world_icon_cmd')).toEqual([{ sourceKind: 'server', sourceId: '2', folder: 'world', imagePath: 'image.png' }]);
  await expect(cards.nth(1).locator('.world-icon img')).toBeVisible();
  await expect(cards.nth(0).locator('.world-icon img')).toHaveCount(0);
  await expect(cards.nth(2).locator('.world-icon img')).toHaveCount(0);
  await button(cards.nth(1), 'Сбросить иконку').click();
  expect((await calls(page, 'set_world_icon_cmd')).at(-1)).toEqual({ sourceKind: 'server', sourceId: '2', folder: 'world', imagePath: null });
  await expect(cards.nth(1).locator('.world-icon img')).toHaveCount(0);
});
