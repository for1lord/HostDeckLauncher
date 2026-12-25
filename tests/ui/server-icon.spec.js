import { test, expect, start, nav, button, calls } from './helpers.js';

test('server avatar can be selected and reset without changing another server', async ({ page }) => {
  await page.addInitScript(() => {
    window.configureFixture = f => {
      f.defaults.pick_server_icon = 'C:\\avatar.png';
      f.defaults.read_server_icon_source_cmd = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==';
      f.handlers.set_server_icon_cmd = ({ serverId, pngData }) => {
        const server = f.boot.servers.find(s => s.id === serverId);
        server.icon = pngData;
        return { ...server };
      };
    };
  });
  await start(page); await nav(page, /^Серверы/);
  await button(page, 'Свойства').click();
  await button(page, 'Выбрать изображение').click();
  expect(await calls(page, 'read_server_icon_source_cmd')).toEqual([{ imagePath: 'C:\\avatar.png' }]);
  await expect.poll(async () => (await calls(page, 'set_server_icon_cmd')).length).toBe(1);
  const selected = await calls(page, 'set_server_icon_cmd');
  expect(selected[0].serverId).toBe(1);
  expect(selected[0].pngData).toMatch(/^data:image\/png;base64,/);
  await expect(page.locator('.sidebar .side-item.active img')).toHaveAttribute('src', /data:image\/png/);
  await expect(page.locator('.props-scroll .stage-emblem img')).toHaveAttribute('src', /data:image\/png/);
  await button(page.locator('.sidebar'), 'Paper QA (S2)').click();
  await expect(page.locator('.sidebar .side-item.active img')).toHaveCount(0);
  await button(page.locator('.sidebar'), /S1/).click();
  await button(page, 'Сбросить иконку').click();
  expect((await calls(page, 'set_server_icon_cmd')).at(-1)).toEqual({ serverId: 1, pngData: null });
  await expect(page.locator('.sidebar .side-item.active img')).toHaveCount(0);
});

test('a late file picker stays bound to the server on which it was opened', async ({ page }) => {
  await page.addInitScript(() => {
    window.configureFixture = f => { f.hold('pick_server_icon'); f.hold('set_server_icon_cmd'); f.defaults.read_server_icon_source_cmd = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg=='; };
  });
  await start(page); await nav(page, /^Серверы/);
  await button(page, 'Свойства').click();
  await button(page, 'Выбрать изображение').click();
  await button(page.locator('.sidebar'), 'Paper QA (S2)').click();
  await page.evaluate(() => window.fixture.pending.pick_server_icon[0].resolve('avatar.png'));
  await expect.poll(async () => (await calls(page, 'set_server_icon_cmd')).length).toBe(1);
  expect((await calls(page, 'set_server_icon_cmd'))[0].serverId).toBe(1);
  await page.evaluate(() => window.fixture.pending.set_server_icon_cmd[0].resolve({ ...window.fixture.boot.servers[0], icon: 'data:image/png;base64,AA==' }));
  await expect(page.locator('.sidebar .side-item.active img')).toHaveCount(0);
});
