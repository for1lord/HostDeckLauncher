import { test, expect, button, nav, start, calls } from './helpers.js';

test('a graceful stop shows saving status and force is a separate confirmed action', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = (f) => {
    f.boot.servers[0].status = 'running';
    f.hold('stop_server_cmd');
  }; });
  await start(page);
  await nav(page, /^Серверы/);
  await button(page, 'Остановить сервер').click();
  await expect(button(page, 'Остановка и сохранение…')).toBeDisabled();
  await expect(button(page, 'Другие действия сервера')).toBeDisabled();
  expect(await calls(page, 'stop_server_cmd')).toEqual([{ serverId: 1 }]);

  await page.evaluate(() => window.fixture.pending.stop_server_cmd[0].reject('Сервер не остановился'));
  await expect(page.getByText('Сервер не остановился', { exact: true })).toBeVisible();
  await button(page, 'Другие действия сервера').click();
  await button(page, 'Принудительно остановить').click();
  expect(await calls(page, 'stop_server_cmd')).toHaveLength(1);
  await expect(page.getByText('Несохранённые изменения могут потеряться.')).toBeVisible();
  await button(page.getByRole('dialog'), 'Остановить принудительно').click();
  expect(await calls(page, 'stop_server_cmd')).toEqual([
    { serverId: 1 },
    { serverId: 1, force: true },
  ]);
  await page.evaluate(() => window.fixture.pending.stop_server_cmd[1].resolve(null));
  await expect(page.getByText('Сервер принудительно остановлен', { exact: true })).toBeVisible();
});
