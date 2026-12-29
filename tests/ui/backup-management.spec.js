import { test, expect, start, nav, button, calls } from './helpers.js';

test('server backups show folder, restore with confirmation and two-step delete', async ({ page }) => {
  await page.addInitScript(() => {
    window.configureFixture = ({ boot, handlers }) => {
      const now = Math.floor(Date.now() / 1000);
      boot.servers[0].backups = {
        mode: 'manual', count: 2, keep: 5, sizeMb: 20.5, last: 'backup-b.zip',
        items: [
          { file: 'backup-b.zip', sizeMb: 10.2, mtime: now },
          { file: 'backup-a.zip', sizeMb: 10.3, mtime: now - 3600 },
        ],
      };
      handlers.restore_server_backup_cmd = ({ serverId, file }) => {
        const current = boot.servers.find(s => s.id === serverId);
        const safety = { file: 'backup-safety.zip', sizeMb: 11.1, mtime: now + 1 };
        const updated = { ...current, backups: { ...current.backups, count: 3, last: safety.file, items: [safety, ...current.backups.items] } };
        boot.servers = boot.servers.map(s => s.id === serverId ? updated : s);
        return updated;
      };
      handlers.delete_server_backup_cmd = ({ serverId, file }) => {
        const current = boot.servers.find(s => s.id === serverId);
        const items = current.backups.items.filter(b => b.file !== file);
        const updated = { ...current, backups: { ...current.backups, count: items.length, items, last: items[0]?.file ?? '—' } };
        boot.servers = boot.servers.map(s => s.id === serverId ? updated : s);
        return updated;
      };
    };
  });
  await start(page);
  await nav(page, /^Серверы/);
  await button(page, 'Бэкапы').click();

  await expect(page.getByRole('heading', { name: /ZIP-бэкапы сервера/ })).toContainText('(2)');
  await button(page, 'Открыть папку').click();
  await expect.poll(async () => (await calls(page, 'open_server_backups_folder_cmd')).at(-1)).toEqual({ serverId: 1 });

  await page.getByRole('button', { name: 'Восстановить backup-a.zip' }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText('backup-a.zip');
  await expect(dialog).toContainText('сохранится отдельным бэкапом');
  await button(dialog, 'Восстановить').click();
  await expect.poll(async () => (await calls(page, 'restore_server_backup_cmd')).at(-1)).toEqual({ serverId: 1, file: 'backup-a.zip' });
  await expect(page.getByRole('button', { name: 'Восстановить backup-safety.zip' })).toBeVisible();
  await expect(page.getByRole('heading', { name: /ZIP-бэкапы сервера/ })).toContainText('(3)');

  await page.getByRole('button', { name: 'Удалить backup-b.zip' }).click();
  expect(await calls(page, 'delete_server_backup_cmd')).toHaveLength(0);
  await page.getByRole('button', { name: 'Подтвердить удаление backup-b.zip' }).click();
  await expect.poll(async () => (await calls(page, 'delete_server_backup_cmd')).at(-1)).toEqual({ serverId: 1, file: 'backup-b.zip' });
  await expect(page.getByRole('button', { name: 'Удалить backup-b.zip' })).toHaveCount(0);
  await expect(page.getByRole('heading', { name: /ZIP-бэкапы сервера/ })).toContainText('(2)');
});

test('server console saves visible log and opens crash-reports folder', async ({ page }) => {
  await page.addInitScript(() => {
    window.configureFixture = ({ defaults }) => {
      defaults.get_server_logs_cmd = '[12:00:00] [Server thread/INFO]: Done (1.2s)';
    };
  });
  await start(page);
  await nav(page, /^Серверы/);
  await button(page, 'Консоль и краши').click();
  await expect(page.locator('.console-body')).toContainText('Done (1.2s)');

  await button(page, 'Сохранить').click();
  await expect.poll(async () => (await calls(page, 'save_text_file_cmd')).at(-1)).toMatchObject({
    suggestedName: 'hostdeck-server-1-latest.log',
    content: '[12:00:00] [Server thread/INFO]: Done (1.2s)',
  });
  await expect(page.locator('.toast')).toContainText('Лог сохранён');

  await button(page, 'Папка крашей').click();
  await expect.poll(async () => (await calls(page, 'open_crash_reports_cmd')).at(-1)).toEqual({ kind: 'server', id: '1' });
});

test('worlds view opens the shared world backups folder', async ({ page }) => {
  await start(page);
  await nav(page, 'Миры');
  await button(page, 'Папка бэкапов').click();
  await expect.poll(async () => (await calls(page, 'open_world_backups_folder_cmd')).length).toBe(1);
});
