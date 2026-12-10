import { test, expect, start, nav, button, calls } from './helpers.js';

const setup = async (page) => {
  await page.addInitScript(() => { window.configureFixture = f => {
    f.boot.servers.forEach(s => { s.status = 'running'; });
    f.defaults.send_server_command_cmd = null;
    f.handlers.set_server_quick_commands_cmd = ({ serverId, commands }) => {
      const server = f.boot.servers.find(s => s.id === serverId);
      server.quickCommands = [...commands]; return { ...server };
    };
  }; });
  await start(page); await nav(page, /^Серверы/); await button(page, 'Консоль и краши').click();
};

test('custom quick commands are persisted per server and insert without sending', async ({ page }) => {
  await setup(page);
  await expect(button(page, 'time set day')).toHaveCount(0);
  await page.getByLabel('Новая быстрая команда').fill('/example:do thing');
  await button(page, 'Добавить').click();
  expect(await calls(page, 'set_server_quick_commands_cmd')).toEqual([{ serverId: 1, commands: ['/example:do thing'] }]);
  await button(page, '/example:do thing').click();
  await expect(page.getByLabel('Команда сервера')).toHaveValue('/example:do thing');
  expect(await calls(page, 'send_server_command_cmd')).toEqual([]);
  await page.locator('.side-item').filter({ hasText: 'Paper QA' }).click();
  await expect(button(page, '/example:do thing')).toHaveCount(0);
  await page.locator('.side-item').first().click();
  await expect(button(page, '/example:do thing')).toBeVisible();
  await button(page, 'Удалить быструю команду /example:do thing').click();
  expect((await calls(page, 'set_server_quick_commands_cmd')).at(-1)).toEqual({ serverId: 1, commands: [] });
});

test('manual help refresh merges server command names and requests subsequent pages', async ({ page }) => {
  await setup(page);
  await page.evaluate(() => {
    const f = window.fixture;
    f.handlers.send_server_command_cmd = ({ serverId, command }) => {
      const lines = command === 'help' ? ['[12:00:00 INFO]: --------- Help: Index (1/2) ---------', '[12:00:00 INFO]: /example:spawn: Custom command']
        : ['[12:00:00 INFO]: --------- Help: Index (2/2) ---------', '[12:00:00 INFO]: /other <value>'];
      for (const line of lines) void f.emit('server-log', { id: serverId, line });
    };
  });
  await button(page, 'Обновить список команд').click();
  await expect.poll(() => calls(page, 'send_server_command_cmd')).toEqual([{ serverId: 1, command: 'help' }, { serverId: 1, command: 'help 2' }]);
  await expect(button(page, 'Обновить список команд')).toBeEnabled({ timeout: 6000 });
  const input = page.getByLabel('Команда сервера');
  await input.fill('/example');
  await expect(page.getByRole('option', { name: /example:spawn/ })).toBeVisible();
  await page.locator('.side-item').filter({ hasText: 'Paper QA' }).click();
  await input.fill('/example');
  await expect(page.getByRole('option', { name: /example:spawn/ })).toHaveCount(0);
  await page.locator('.side-item').first().click();
  await input.fill('/other');
  await expect(page.getByRole('option', { name: /other/ })).toBeVisible();
});
