import { test, expect, button, nav, start, calls } from './helpers.js';

const label = 'Восстанавливать недостающие моды сборки';
test('repair defaults on, independently of updates, and the switch survives leaving settings', async ({ page }) => {
  await start(page); await nav(page, 'Настройки');
  const repair = page.getByRole('switch', { name: label });
  await expect(repair).toHaveAttribute('aria-checked', 'true');
  await repair.click();
  await expect(repair).toHaveAttribute('aria-checked', 'false');
  expect((await calls(page, 'update_settings')).at(-1).settings).toMatchObject({ repairClientPackMods: false, autoUpdateMods: false });
  await nav(page, 'Профили'); await nav(page, 'Настройки');
  await expect(repair).toHaveAttribute('aria-checked', 'false');
  await page.evaluate(() => { window.fixture.handlers.update_settings = () => { throw Error('Не удалось сохранить'); }; });
  await repair.click();
  await expect(page.getByText(/Не удалось сохранить/)).toBeVisible();
  await expect(repair).toHaveAttribute('aria-checked', 'false');
});

test('a partial native repair refreshes only the affected profile and leaves the manual list in its log', async ({ page }) => {
  await start(page);
  await page.evaluate(() => {
    const { handlers, emit } = window.fixture;
    handlers.launch_instance_cmd = async ({ instanceId }) => {
      const id = instanceId;
      handlers.list_installed_content_cmd = ({ targetId }) => targetId === id ? [{ file: 'library.jar', enabled: true, sizeBytes: 12 }] : [];
      await emit('instance-log', { id, line: '[HostDeck] Не восстановлен restricted.jar: CurseForge не предоставил прямую загрузку' });
      await emit('client-pack-restored', { id, count: 1 });
      throw Error('Не восстановлены моды сборки (1): restricted.jar. Список и причины — «Логи и краши».');
    };
  });
  await button(page, 'Играть').click();
  await expect(page.getByText(/восстановлено модов сборки — 1/)).toBeVisible();
  await expect(button(page, 'Контент (1)')).toBeVisible();
  await expect(button(page, 'Играть')).toBeEnabled();
  await button(page, 'Логи и краши').click();
  await expect(page.locator('.console-body')).toContainText('Не восстановлен restricted.jar');
  const n = (await calls(page, 'list_installed_content_cmd')).length;
  await page.evaluate(() => window.fixture.emit('client-pack-restored', { id: 'forge', count: 2 }));
  await expect(page.getByText('Forge QA: восстановлено модов сборки — 2')).toBeVisible();
  expect(await calls(page, 'list_installed_content_cmd')).toHaveLength(n);
  expect(await calls(page, 'start_server_cmd')).toHaveLength(0);
});
