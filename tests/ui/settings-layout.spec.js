import { test, expect, button, nav, start, calls } from './helpers.js';

test('Java manager is below the settings form in the same scrollable page and remains usable', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = ({ boot, handlers }) => {
    handlers.install_java = ({ major }) => [...boot.javas, { label: `Test JDK ${major}`, major,
      path: `C:\\Java\\jdk-${major}\\bin\\java.exe`, managed: true }];
  }; });
  await start(page); await nav(page, 'Настройки');
  const form = page.locator('form.card').filter({ hasText: 'Настройки лаунчера' });
  const java = page.locator('.card').filter({ has: page.getByRole('heading', { name: 'Менеджер Java (Adoptium Temurin)' }) });
  const scroller = page.locator('.view-scroll').filter({ has: form });
  await expect(java).toHaveCount(1);
  for (const [width, height] of [[1200, 748], [640, 427]]) {
    await page.setViewportSize({ width, height });
    await scroller.evaluate(el => { el.scrollTop = 0; });
    const layout = await scroller.evaluate(el => {
      const form = el.querySelector('form.card').getBoundingClientRect();
      const java = [...el.querySelectorAll('.card')].find(c => c.querySelector('h3')?.textContent.includes('Менеджер Java')).getBoundingClientRect();
      return { formBottom: form.bottom, formLeft: form.left, javaTop: java.top, javaLeft: java.left,
        scrollable: el.scrollHeight > el.clientHeight };
    });
    expect(layout.javaTop).toBeGreaterThanOrEqual(layout.formBottom);
    expect(Math.abs(layout.javaLeft - layout.formLeft)).toBeLessThan(2);
    expect(layout.scrollable).toBe(true);
    await java.scrollIntoViewIfNeeded();
    await expect(button(java, 'Скачать Java 21')).toBeInViewport();
    expect(await scroller.evaluate(el => el.scrollTop)).toBeGreaterThan(0);
  }
  await button(java, 'Скачать Java 21').click();
  expect(await calls(page, 'install_java')).toEqual([{ major: 21 }]);
  await expect(java).toContainText('Test JDK 21');
});

test('settings stay centered and readable on wide screens and fit narrow screens', async ({ page }) => {
  await start(page); await nav(page, 'Настройки');
  const scroller = page.locator('.settings-view');
  for (const [width, height] of [[1920, 1080], [1382, 892], [640, 427]]) {
    await page.setViewportSize({ width, height });
    const sizes = await scroller.evaluate(el => {
      const bounds = el.getBoundingClientRect();
      const cards = [...el.querySelectorAll(':scope > .card, :scope > .settings-stack > .card')]
        .map(card => { const { left, right, width } = card.getBoundingClientRect(); return { left, right, width }; });
      return { left: bounds.left, right: bounds.right, scrollWidth: el.scrollWidth, clientWidth: el.clientWidth, cards };
    });
    expect(sizes.scrollWidth).toBe(sizes.clientWidth);
    for (const card of sizes.cards) {
      expect(card.width).toBeLessThanOrEqual(600);
      expect(Math.abs((card.left - sizes.left) - (sizes.right - card.right))).toBeLessThan(3);
    }
    expect(sizes.cards).toHaveLength(3);
    if (width === 640) expect(sizes.cards[0].width).toBeGreaterThan(sizes.clientWidth - 3);
  }
  await button(page, 'Скачать Java 21').scrollIntoViewIfNeeded();
  await expect(button(page, 'Скачать Java 21')).toBeVisible();
});
