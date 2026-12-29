import { test, expect, start, button, calls } from './helpers.js';

test('profile storage shows breakdown, opens folder, cleans logs with confirmation and logs actions', async ({ page }) => {
  await page.addInitScript(() => {
    window.configureFixture = ({ defaults, handlers }) => {
      defaults.get_instance_logs = 'line one\nline two';
      let storage = {
        totalBytes: 536870912,
        parts: [
          { key: 'mods', bytes: 7340032 },
          { key: 'saves', bytes: 12582912 },
          { key: 'config', bytes: 1048576 },
          { key: 'logs', bytes: 524288 },
        ],
      };
      handlers.get_instance_storage_cmd = () => storage;
      handlers.clear_instance_logs_cmd = () => {
        storage = { ...storage, totalBytes: storage.totalBytes - 524288, parts: storage.parts.filter(p => p.key !== 'logs') };
        return 524288;
      };
    };
  });
  await start(page);
  const card = page.locator('.card').filter({ hasText: 'Хранилище профиля' });
  await expect(card).toContainText('512.0 MB');
  await expect(card).toContainText('Моды: 7.0 MB');
  await expect(card).toContainText('Миры: 12.0 MB');
  await expect(card).toContainText('Конфиги: 1.0 MB');
  await expect(card).toContainText('Логи: 512 KB');

  await button(card, 'Открыть папку .minecraft').click();
  await expect.poll(async () => (await calls(page, 'open_data_dir')).at(-1)).toEqual({ instanceId: 'fabric-smp-1' });

  await button(card, 'Очистить логи и краши').click();
  expect(await calls(page, 'clear_instance_logs_cmd')).toHaveLength(0);
  await button(card, 'Подтвердить очистку').click();
  await expect.poll(async () => (await calls(page, 'clear_instance_logs_cmd')).at(-1)).toEqual({ instanceId: 'fabric-smp-1' });
  await expect(card).not.toContainText('Логи:');
  await expect(card).toContainText('511.5 MB');

  await button(page, 'Логи и краши').click();
  await button(page, 'Сохранить лог').click();
  await expect.poll(async () => (await calls(page, 'save_text_file_cmd')).at(-1)).toMatchObject({
    suggestedName: 'hostdeck-fabric-smp-1-latest.log',
    content: 'line one\nline two',
  });
  await button(page, 'Открыть crash-reports').click();
  await expect.poll(async () => (await calls(page, 'open_crash_reports_cmd')).at(-1)).toEqual({ kind: 'instance', id: 'fabric-smp-1' });
});
