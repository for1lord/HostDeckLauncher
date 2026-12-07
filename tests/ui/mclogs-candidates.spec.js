import { test, expect, button, start, calls } from './helpers.js';
import { versionHints, matchesExactVersion, prioritizeCandidates } from '../../src/lib/mclogsCandidates.ts';

const logline = " - Mod 'Nvidium' (nvidium) 0.2.6 requires version 0.5.7 or version 0.5.8 of mod 'Sodium' (sodium), which can't be loaded due to other constraints!";
const analysis = [{ message: 'Nvidium needs Sodium', solutions: ["Install the mod 'Sodium' with version 0.5.7 or 0.5.8."], lines: [logline] }];

test('only supported mclo.gs requirements with an unambiguous ID in the entry produce version hints', () => {
  expect(versionHints(analysis)).toEqual([{ id: 'sodium', name: 'Sodium', versions: ['0.5.7', '0.5.8'] }]);
  expect(versionHints([{ ...analysis[0], lines: [logline, "mod 'Sodium' (different)" ] }])).toEqual([]);
  expect(versionHints([{ ...analysis[0], lines: [] }])).toEqual([]);
  expect(versionHints([{ ...analysis[0], solutions: ["Install the mod 'Sodium' with version >=0.5.7."] }])).toEqual([{ id: 'sodium', name: 'Sodium', versions: ['>=0.5.7'] }]);
  expect(versionHints([{ ...analysis[0], solutions: ["Install the mod 'Sodium' with version ~0.5.7."] }])).toEqual([]);
  expect(versionHints([{ ...analysis[0], solutions: ["Remove the mod 'Sodium'."] }])).toEqual([]);
  expect(matchesExactVersion('0.5.7+mc1.20.1', '0.5.7')).toBe(true);
  expect(matchesExactVersion('0.5.70', '0.5.7')).toBe(false);
  expect(matchesExactVersion('0.5.7+foo', '0.5.7+bar')).toBe(false);
  for (const [actual, required, expected] of [
    ['0.5.8+mc1.20.1', '>=0.5.7', true], ['1.0.0', '1', true], ['1.0', '>=1', true], ['0.5.6', '>=0.5.7', false],
    ['2.0', '>=1.0, <2.0', false], ['1.9.9', '>=1.0, <2.0', true],
    ['2.1.4', '2.1.x', true], ['2.2.0', '2.1.x', false],
    ['2.1.4-beta', '>=2.0', false], ['2.1.4-beta', '2.1.x', false],
    ['999999999999999999999.0', '>=1.0', false],
  ]) expect(matchesExactVersion(actual, required)).toBe(expected);
  const sorted = prioritizeCandidates([{ versionNumber: '0.5.70' }, { versionNumber: 'mc1.20.1-0.5.8' }], ['0.5.8']);
  expect(sorted[0].versionNumber).toBe('mc1.20.1-0.5.8');
});

test('consent precedes mclo.gs analysis and replacement requires separate confirmation', async ({ page }) => {
  const file = { id: 'sodium', file: 'sodium-old.jar', sha1: 'a'.repeat(40) };
  const candidate = { id: 'new-version', name: 'Sodium', versionNumber: 'mc1.20.1-0.5.8', fileName: 'sodium-new.jar', sha1: 'b'.repeat(40), gameVersions: ['1.20.1'], loaders: ['fabric'] };
  await page.addInitScript(({ analysis, file, candidate }) => { window.configureFixture = f => {
    f.boot.instances[0].loader = 'fabric'; f.boot.instances[0].mcVersion = '1.20.1'; f.boot.instances[0].status = 'stopped';
    f.defaults.plan_mod_conflicts = [];
    f.defaults.analyse_mclogs_cmd = analysis;
    f.defaults.find_conflict_mod = file;
    f.handlers.list_installed_content_cmd = () => [{ file: file.file, sha1: file.sha1, enabled: true, sizeBytes: 2, versionPinned: true }];
    f.defaults.list_mod_versions = [candidate];
    f.defaults.verify_suggested_mod_version = { version: '0.5.8+mc1.20.1', sha1: candidate.sha1 };
    f.defaults.change_mod_version = candidate.fileName;
  }; }, { analysis, file, candidate });
  await start(page); await button(page, 'Логи и краши').click();
  await button(page, 'Проверить совместимость модов').click();
  const modal = page.getByRole('dialog', { name: 'Проверка совместимости модов' });
  await button(modal, 'Подобрать версии через mclo.gs').click();
  await expect(modal).toContainText('Сервис получит его целиком');
  expect(await calls(page, 'analyse_mclogs_cmd')).toHaveLength(0);
  await button(modal, 'Отправить и подобрать').click();
  const advice = modal.getByRole('region', { name: 'Рекомендации mclo.gs' });
  await expect(advice).toContainText('0.5.8+mc1.20.1');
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
  expect(request.selection).toEqual({ kind: 'catalog', versionId: 'new-version', expectedSha1: candidate.sha1 });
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
  await button(page, 'Проверить совместимость модов').click();
  const modal = page.getByRole('dialog', { name: 'Проверка совместимости модов' });
  await button(modal, 'Подобрать версии через mclo.gs').click();
  await button(modal, 'Отправить и подобрать').click();
  await expect(modal).toContainText('Среди проверенных версий установленного мода совпадений не найдено');
  expect(await calls(page, 'analyse_mclogs_cmd')).toEqual([{ kind: 'server', id: '2' }]);
  expect((await calls(page, 'find_conflict_mod'))[0]).toMatchObject({ target: { targetKind: 'server', targetId: '2' }, id: 'sodium' });
  expect(await calls(page, 'list_mod_versions')).toEqual([]);
  expect(await calls(page, 'change_mod_version')).toEqual([]);
});

test('a Modrinth label alone cannot authorize a version when the downloaded manifest or hash disagrees', async ({ page }) => {
  const file = { id: 'sodium', file: 'sodium.jar', sha1: 'a'.repeat(40) };
  const versions = [
    { id: 'wrong-manifest', versionNumber: 'mc1.20.1-0.5.8', fileName: 'wrong.jar', sha1: 'b'.repeat(40) },
    { id: 'wrong-hash', versionNumber: 'mc1.20.1-0.5.7', fileName: 'other.jar', sha1: 'c'.repeat(40) },
  ];
  await page.addInitScript(({ analysis, file, versions }) => { window.configureFixture = f => {
    Object.assign(f.boot.instances[0], { loader: 'fabric', mcVersion: '1.20.1', status: 'stopped' });
    f.defaults.plan_mod_conflicts = []; f.defaults.analyse_mclogs_cmd = analysis;
    f.defaults.find_conflict_mod = file;
    f.handlers.list_installed_content_cmd = () => [{ file: file.file, sha1: file.sha1, enabled: true, sizeBytes: 1 }];
    f.defaults.list_mod_versions = versions;
    f.handlers.verify_suggested_mod_version = ({ versionId }) => versionId === 'wrong-manifest'
      ? { version: '0.5.9', sha1: 'b'.repeat(40) } : { version: '0.5.7', sha1: 'd'.repeat(40) };
  }; }, { analysis, file, versions });
  await start(page); await button(page, 'Логи и краши').click(); await button(page, 'Проверить совместимость модов').click();
  const d = page.getByRole('dialog', { name: 'Проверка совместимости модов' });
  await button(d, 'Подобрать версии через mclo.gs').click(); await button(d, 'Отправить и подобрать').click();
  await expect(d).toContainText('Среди проверенных версий установленного мода совпадений не найдено');
  await expect(button(d, 'Выбрать…')).toHaveCount(0);
  expect(await calls(page, 'verify_suggested_mod_version')).toHaveLength(2);
  expect(await calls(page, 'change_mod_version')).toHaveLength(0);
});

test('range advice is checked against actual JAR metadata before offering a replacement', async ({ page }) => {
  const file = { id: 'sodium', file: 'sodium.jar', sha1: 'a'.repeat(40) };
  const problem = [{ ...analysis[0], solutions: ["Install the mod 'Sodium' with version >=0.5.7, <0.6.0."] }];
  await page.addInitScript(({ file, problem }) => { window.configureFixture = f => {
    Object.assign(f.boot.instances[0], { loader: 'fabric', mcVersion: '1.20.1', status: 'stopped' });
    f.defaults.plan_mod_conflicts = []; f.defaults.analyse_mclogs_cmd = problem;
    f.defaults.find_conflict_mod = file;
    f.handlers.list_installed_content_cmd = () => [{ file: file.file, sha1: file.sha1, enabled: true, sizeBytes: 1 }];
    f.defaults.list_mod_versions = [
      { id: 'too-new', versionNumber: 'mc1.20.1-0.6.0', fileName: 'new.jar', sha1: 'b'.repeat(40) },
      { id: 'works', versionNumber: 'mc1.20.1-0.5.8', fileName: 'works.jar', sha1: 'c'.repeat(40) },
    ];
    f.handlers.verify_suggested_mod_version = ({ versionId }) => versionId === 'too-new'
      ? { version: '0.6.0', sha1: 'b'.repeat(40) } : { version: '0.5.8+mc1.20.1', sha1: 'c'.repeat(40) };
  }; }, { file, problem });
  await start(page); await button(page, 'Логи и краши').click(); await button(page, 'Проверить совместимость модов').click();
  const modal = page.getByRole('dialog', { name: 'Проверка совместимости модов' });
  await button(modal, 'Подобрать версии через mclo.gs').click(); await button(modal, 'Отправить и подобрать').click();
  const advice = modal.getByRole('region', { name: 'Рекомендации mclo.gs' });
  await expect(advice).toContainText('works.jar');
  await expect(advice).not.toContainText('new.jar');
  await expect(button(advice, 'Выбрать…')).toHaveCount(1);
  expect(await calls(page, 'change_mod_version')).toHaveLength(0);
});

test('explains catalog errors rather than silently reporting no match', async ({ page }) => {
  const file = { id: 'sodium', file: 'sodium.jar', sha1: 'a'.repeat(40) };
  await page.addInitScript(({ analysis, file }) => { window.configureFixture = f => {
    Object.assign(f.boot.instances[0], { loader: 'fabric', mcVersion: '1.20.1', status: 'stopped' });
    f.defaults.plan_mod_conflicts = []; f.defaults.analyse_mclogs_cmd = analysis;
    f.defaults.find_conflict_mod = file;
    f.handlers.list_installed_content_cmd = () => [{ file: file.file, sha1: file.sha1, enabled: true, sizeBytes: 1 }];
    f.handlers.list_mod_versions = () => { throw Error('Проект не найден по SHA-1 этого JAR'); };
  }; }, { analysis, file });
  await start(page); await button(page, 'Логи и краши').click(); await button(page, 'Проверить совместимость модов').click();
  const modal = page.getByRole('dialog', { name: 'Проверка совместимости модов' });
  await button(modal, 'Подобрать версии через mclo.gs').click(); await button(modal, 'Отправить и подобрать').click();
  await expect(modal).toContainText('Проект не найден по SHA-1 этого JAR');
  expect(await calls(page, 'change_mod_version')).toHaveLength(0);
});
