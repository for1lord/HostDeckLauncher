import { test, expect, start, nav, button, calls } from './helpers.js';

test('Java selection is saved for the chosen server and applies on the next start', async ({ page }) => {
  await page.addInitScript(() => {
    window.configureFixture = f => {
      f.boot.javas = [
        { major: 17, path: 'C:\\Java 17\\bin\\java.exe', label: 'Java 17', managed: false },
        { major: 21, path: 'C:\\Java 21\\bin\\java.exe', label: 'Java 21', managed: true },
      ];
      f.handlers.update_server_cmd = ({ server }) => {
        const row = f.boot.servers.find(s => s.id === server.id);
        Object.assign(row, server);
        return { ...row };
      };
    };
  });
  await start(page); await nav(page, /^Серверы/); await button(page, 'Свойства').click();
  const choice = page.getByLabel('Java для сервера');
  await expect(choice).toHaveValue('');
  await choice.selectOption('C:\\Java 21\\bin\\java.exe');
  await button(page, 'Применить').click();
  expect(await calls(page, 'update_server_cmd')).toEqual([expect.objectContaining({ server: expect.objectContaining({ id: 1, javaPath: 'C:\\Java 21\\bin\\java.exe' }) })]);
  await expect(choice).toHaveValue('C:\\Java 21\\bin\\java.exe');
  await button(page.locator('.sidebar'), 'Paper QA (S2)').click();
  await expect(choice).toHaveValue('');
  await button(page.locator('.sidebar'), /S1/).click();
  await expect(choice).toHaveValue('C:\\Java 21\\bin\\java.exe');
  await choice.selectOption('');
  await button(page, 'Применить').click();
  expect((await calls(page, 'update_server_cmd')).at(-1).server.javaPath).toBe('');
});
