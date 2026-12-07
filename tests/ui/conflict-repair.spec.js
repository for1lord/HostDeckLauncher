import { test, expect, button, nav, start, calls, tickServers } from './helpers.js';

const files = [
  { id: 'nvidium', file: 'nvidium.jar', sha1: 'a'.repeat(40) },
  { id: 'nightconfigfixes', file: 'night.jar', sha1: 'b'.repeat(40) },
];

test('client conflict workaround requires a separate confirmation and keeps exact target', async ({ page }) => {
  await page.addInitScript(files => { window.configureFixture = f => {
    f.boot.instances[0].loader = 'fabric';
    f.boot.instances[0].status = 'stopped';
    f.defaults.plan_mod_conflicts = files;
    f.defaults.disable_conflicting_mod = null;
  }; }, files);
  await start(page);
  expect(await calls(page, 'plan_mod_conflicts')).toHaveLength(0);
  await button(page, 'Логи и краши').click();
  expect(await calls(page, 'plan_mod_conflicts')).toHaveLength(0);
  expect(await calls(page, 'analyse_mclogs_cmd')).toHaveLength(0);
  await button(page, 'Проверить совместимость модов').click();
  const modal = page.getByRole('dialog', { name: 'Проверка совместимости модов' });
  await expect(modal).toContainText('совместимость со всеми остальными модами не проверяется');
  await expect(modal.getByRole('listitem')).toHaveCount(2);
  const before = await calls(page, 'plan_mod_conflicts');
  expect(before).toHaveLength(1);
  expect(before[0].target).toMatchObject({ targetKind: 'instance', loader: 'fabric' });
  await button(modal.getByRole('listitem').first(), 'Отключить…').click();
  expect(await calls(page, 'disable_conflicting_mod')).toHaveLength(0);
  await button(modal, 'Отмена').click();
  expect(await calls(page, 'disable_conflicting_mod')).toHaveLength(0);
  await button(modal.getByRole('listitem').first(), 'Отключить…').click();
  await button(modal, 'Подтвердить отключение').click();
  await expect(modal.getByRole('listitem')).toHaveCount(1);
  expect(await calls(page, 'disable_conflicting_mod')).toEqual([{ target: before[0].target, selected: files[0] }]);
  await expect(page.locator('.toast-wrap')).toContainText('nvidium.jar');
});

test('server repair uses server target, refuses while running, and reports revalidation failures', async ({ page }) => {
  await page.addInitScript(files => { window.configureFixture = f => {
    Object.assign(f.boot.servers[1], { name: 'Fabric QA', core: 'fabric', mcVersion: '1.20.1', status: 'running' });
    f.defaults.plan_mod_conflicts = files;
    f.handlers.disable_conflicting_mod = () => { throw Error('Лог или файл изменился'); };
  }; }, files);
  await start(page); await nav(page, /^Серверы/);
  await page.locator('.side-item').filter({ hasText: 'Fabric QA' }).click();
  await button(page, 'Консоль и краши').click();
  await expect(button(page, 'Проверить совместимость модов')).toBeDisabled();
  expect(await calls(page, 'plan_mod_conflicts')).toHaveLength(0);
  expect(await calls(page, 'analyse_mclogs_cmd')).toHaveLength(0);
  await page.evaluate(() => { window.fixture.boot.servers[1].status = 'stopped'; });
  await tickServers(page);
  await button(page, 'Проверить совместимость модов').click();
  const modal = page.getByRole('dialog', { name: 'Проверка совместимости модов' });
  await expect(modal.getByRole('listitem')).toHaveCount(2);
  const target = (await calls(page, 'plan_mod_conflicts'))[0].target;
  expect(target).toEqual({ targetKind: 'server', targetId: '2', loader: 'fabric', mcVersion: '1.20.1' });
  await button(modal.getByRole('listitem').first(), 'Отключить…').click();
  await button(modal, 'Подтвердить отключение').click();
  await expect(modal.getByRole('alert')).toContainText('Лог или файл изменился');
  expect(await calls(page, 'disable_conflicting_mod')).toEqual([{ target, selected: files[0] }]);
});

test('delete is a separate irreversible confirmation and targets the exact conflict', async ({ page }) => {
  await page.addInitScript(files => { window.configureFixture = f => {
    f.boot.instances[0].loader = 'fabric'; f.boot.instances[0].status = 'stopped';
    f.defaults.plan_mod_conflicts = files; f.defaults.delete_conflicting_mod = null;
  }; }, files);
  await start(page); await button(page, 'Логи и краши').click();
  await button(page, 'Проверить совместимость модов').click();
  const modal = page.getByRole('dialog', { name: 'Проверка совместимости модов' });
  const conflict = modal.getByRole('listitem').filter({ hasText: 'nvidium.jar' });
  await button(conflict, 'Удалить…').click();
  await expect(modal).toContainText('без возможности восстановления');
  expect(await calls(page, 'delete_conflicting_mod')).toEqual([]);
  await button(modal, 'Отмена').click();
  expect(await calls(page, 'delete_conflicting_mod')).toEqual([]);
  await button(conflict, 'Удалить…').click();
  await button(modal, 'Подтвердить удаление').click();
  expect((await calls(page, 'delete_conflicting_mod'))[0]).toMatchObject({ target: { targetKind: 'instance' }, selected: files[0] });
  await expect(conflict).toHaveCount(0);
});
