import { test, expect, button, start, calls } from './helpers.js';
import { versionHints, matchesExactVersion } from '../../src/lib/mclogsCandidates.ts';

const logline = " - Mod 'Nvidium' (nvidium) 0.2.6 requires version 0.5.7 or version 0.5.8 of mod 'Sodium' (sodium), which can't be loaded due to other constraints!";
const analysis = [{ message: 'Nvidium needs Sodium', solutions: ["Install the mod 'Sodium' with version 0.5.7 or 0.5.8."], lines: [logline] }];

test('only exact mclo.gs requirements with an unambiguous ID in the entry produce version hints', () => {
  expect(versionHints(analysis)).toEqual([{ id: 'sodium', name: 'Sodium', versions: ['0.5.7', '0.5.8'] }]);
  expect(versionHints([{ ...analysis[0], lines: [logline, "mod 'Sodium' (different)" ] }])).toEqual([]);
  expect(versionHints([{ ...analysis[0], lines: [] }])).toEqual([]);
  expect(versionHints([{ ...analysis[0], solutions: ["Install the mod 'Sodium' with version >=0.5.7."] }])).toEqual([]);
  expect(versionHints([{ ...analysis[0], solutions: ["Remove the mod 'Sodium'."] }])).toEqual([]);
  expect(matchesExactVersion('0.5.7+mc1.20.1', '0.5.7')).toBe(true);
  expect(matchesExactVersion('0.5.70', '0.5.7')).toBe(false);
  expect(matchesExactVersion('0.5.7+foo', '0.5.7+bar')).toBe(false);
});

test('consent precedes mclo.gs analysis and replacement requires separate confirmation', async ({ page }) => {
  const file = { id: 'sodium', file: 'sodium-old.jar', sha1: 'a'.repeat(40) };
  const candidate = { id: 'new-version', name: 'Sodium', versionNumber: '0.5.7+mc1.20.1', fileName: 'sodium-new.jar', sha1: 'b'.repeat(40), gameVersions: ['1.20.1'], loaders: ['fabric'] };
  await page.addInitScript(({ analysis, file, candidate }) => { window.configureFixture = f => {
    f.boot.instances[0].loader = 'fabric'; f.boot.instances[0].mcVersion = '1.20.1'; f.boot.instances[0].status = 'stopped';
    f.defaults.plan_mod_conflicts = [];
    f.defaults.analyse_mclogs_cmd = analysis;
    f.defaults.find_conflict_mod = file;
    f.handlers.list_installed_content_cmd = () => [{ file: file.file, sha1: file.sha1, enabled: true, sizeBytes: 2, versionPinned: true }];
    f.defaults.list_mod_versions = [candidate];
    f.defaults.change_mod_version = candidate.fileName;
  }; }, { analysis, file, candidate });
  await start(page); await button(page, 'Логи и краши').click();
  await button(page, 'Исправить конфликт модов').click();
  const modal = page.getByRole('dialog', { name: 'Исправление конфликтов модов' });
  await button(modal, 'Подобрать версии через mclo.gs').click();
  await expect(modal).toContainText('Сервис получит его целиком');
  expect(await calls(page, 'analyse_mclogs_cmd')).toHaveLength(0);
  await button(modal, 'Отправить и подобрать').click();
  const advice = modal.getByRole('region', { name: 'Рекомендации mclo.gs' });
  await expect(advice).toContainText('0.5.7+mc1.20.1');
  await expect(advice).toContainText('текущая версия закреплена');
  expect(await calls(page, 'analyse_mclogs_cmd')).toHaveLength(1);
  expect((await calls(page, 'find_conflict_mod'))[0].id).toBe('sodium');
  expect(await calls(page, 'change_mod_version')).toHaveLength(0);
  await button(advice, 'Выбрать…').click();
  await expect(modal).toContainText('не гарантирует совместимость всей сборки');
  expect(await calls(page, 'change_mod_version')).toHaveLength(0);
  await button(modal, 'Отмена замены').click();
  await button(advice, 'Выбрать…').click();
  await button(modal, 'Подтвердить замену').click();
  const [request] = await calls(page, 'change_mod_version');
  expect(request.target).toMatchObject({ targetKind: 'instance', file: file.file, sha1: file.sha1 });
  expect(request.selection).toEqual({ kind: 'catalog', versionId: 'new-version' });
  await expect(modal).toContainText('Повторите запуск и анализ');
});

test('server mclo.gs analysis stays on the selected server and never guesses an unknown JAR', async ({ page }) => {
  await page.addInitScript(analysis => { window.configureFixture = f => {
    Object.assign(f.boot.servers[1], { name: 'Fabric QA', core: 'fabric', mcVersion: '1.20.1', status: 'stopped' });
    f.defaults.plan_mod_conflicts = [];
    f.defaults.analyse_mclogs_cmd = analysis;
    f.defaults.find_conflict_mod = null;
  }; }, analysis);
  await start(page);
  await button(page.locator('.rail'), /^Серверы/).click();
  await page.locator('.side-item').filter({ hasText: 'Fabric QA' }).click();
  await button(page, 'Консоль и краши').click();
  await button(page, 'Исправить конфликт модов').click();
  const modal = page.getByRole('dialog', { name: 'Исправление конфликтов модов' });
  await button(modal, 'Подобрать версии через mclo.gs').click();
  await button(modal, 'Отправить и подобрать').click();
  await expect(modal).toContainText('Точную версию установленного мода в каталоге найти не удалось');
  expect(await calls(page, 'analyse_mclogs_cmd')).toEqual([{ kind: 'server', id: '2' }]);
  expect((await calls(page, 'find_conflict_mod'))[0]).toMatchObject({ target: { targetKind: 'server', targetId: '2' }, id: 'sodium' });
  expect(await calls(page, 'list_mod_versions')).toEqual([]);
  expect(await calls(page, 'change_mod_version')).toEqual([]);
});
