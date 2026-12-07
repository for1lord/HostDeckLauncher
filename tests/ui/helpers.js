import { test as base, expect } from '@playwright/test';

export const test = base.extend({
  page: async ({ page }, use) => {
    const errors = [];
    page.on('pageerror', (e) => errors.push(e.stack || e.message));
    await use(page);
    expect(errors).toEqual([]);
    expect(await page.evaluate(() => window.fixture.unexpected)).toEqual([]);
  },
});
export { expect };
export const button = (page, name) => page.getByRole('button', { name, exact: typeof name === 'string' });
export const nav = (page, name) => button(page.locator('.rail'), name).click();
export const start = async (page) => {
  await page.goto('/tests/ui/launcher.html');
  await expect(page.locator('.main')).toBeVisible();
  await expect(page.getByText('Загрузка HostDeck Launcher...')).toHaveCount(0);
};
export const calls = (page, cmd) => page.evaluate((cmd) => window.fixture.calls.filter((c) => c.cmd === cmd).map((c) => c.args), cmd);
export const tickServers = (page) => page.evaluate(() => window.fixture.emit('servers-tick', window.fixture.boot.servers.map((s) => ({ ...s, cpu: s.cpu + 1 }))));

export const catalogNav = async (page) => nav(page, 'Каталог');
export const openCatalogMenu = async (page, label) => {
  const details = page.locator(`.catalog-view details[aria-label="${label}"]`);
  await expect(details).toBeVisible();
  if (!await details.evaluate(el => el.open)) await details.locator('summary').click();
};
export const catalogChoice = async (page, name) => {
  await openCatalogMenu(page, 'Источник и тип контента');
  await button(page.getByLabel('Источник и тип контента'), name).click();
};
export const openCatalogControls = async (page) => openCatalogMenu(page, 'Фильтры каталога');

export async function selectCatalogFilter(locator, value) {
  await locator.click();
  const options = locator.locator('..').locator('.filter-option');
  const values = await options.evaluateAll(buttons => buttons.map(b => b.dataset.value));
  const index = values.indexOf(value);
  if (index < 0) throw new Error(`Missing filter option: ${value}`);
  await options.nth(index).click();
}
