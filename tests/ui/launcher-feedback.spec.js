import { test, expect, button, start, calls } from './helpers.js';

test('task progress fits at all scales, narrow mode respects manual changes without saving them', async ({ page }) => {
  await page.addInitScript(() => { window.configureFixture = f => {
    f.boot.instances[0].status = 'running';
    f.boot.instances[1].status = 'preparing';
  }; });
  await start(page);
  await page.evaluate(() => window.fixture.emit('task-progress', {
    taskId: 'assets', pct: 42, done: false, label: 'Загрузка ресурсов Minecraft '.repeat(5),
  }));
  const pill = page.locator('.task-pill');
  await expect(page.locator('.rail-btn.active .rail-count')).toHaveText('1');
  await expect(page.locator('.side-item').nth(1)).toHaveAccessibleDescription(/Подготовка/);
  for (const [w, h] of [[1380, 860], [960, 640]]) {
    for (let scale = 80; scale <= 150; scale += 5) {
      const width = Math.round(w * 100 / scale);
      await page.setViewportSize({ width, height: Math.round(h * 100 / scale) });
      await expect(page.locator('.sidebar.collapsed')).toHaveCount(width <= 760 ? 1 : 0);
      await expect(pill).toBeInViewport({ ratio: 1 });
      await expect(pill.locator('.task-pill-pct')).toBeInViewport({ ratio: 1 });
      expect(await page.locator('.rail-label').evaluateAll(nodes =>
        nodes.every(n => n.offsetHeight <= Math.ceil(parseFloat(getComputedStyle(n).lineHeight))))).toBe(true);
    }
  }
  await button(page, 'Развернуть панель').click();
  await expect(page.locator('.sidebar.collapsed')).toHaveCount(0);
  await expect(pill).toBeInViewport({ ratio: 1 });
  await pill.click();
  await expect(page.locator('.task-pop')).toBeInViewport({ ratio: 1 });
  await page.keyboard.press('Escape');
  await expect(pill).toBeFocused();
  await button(page, 'Свернуть панель').click();
  await button(page.locator('.rail'), 'Серверы').click();
  await expect(page.locator('.sidebar.collapsed')).toHaveCount(1);
  await expect(pill.locator('.task-pill-pct')).toBeInViewport({ ratio: 1 });
  await page.setViewportSize({ width: 960, height: 640 });
  await expect(page.locator('.sidebar.collapsed')).toHaveCount(0);
  expect(await calls(page, 'update_settings')).toHaveLength(0);
});

test('a repeated toast stays paused until both focus and hover leave', async ({ page }) => {
  await start(page);
  await page.clock.install();
  const notify = () => page.evaluate(() => window.fixture.emit('server-stop-error', 'Ошибка остановки'));
  await notify();
  const close = button(page, 'Скрыть уведомление');
  await close.hover();
  await close.focus();
  await notify();
  await expect(page.locator('.toast-count')).toHaveText('×2');
  await page.mouse.move(1, 1);
  await page.clock.fastForward(31000);
  await expect(close).toBeFocused();
  await close.hover();
  await close.blur();
  await page.clock.fastForward(31000);
  await expect(close).toBeVisible();
  await page.mouse.move(1, 1);
  await page.clock.fastForward(31000);
  await expect(close).toHaveCount(0);
});

test('errors survive a burst of ordinary notices and can be dismissed', async ({ page }) => {
  await start(page);
  await page.evaluate(async () => {
    const { emit } = window.fixture;
    await emit('server-stop-error', 'Ошибка остановки');
    for (let i = 0; i < 6; i++) await emit('client-pack-restored', { id: 'pack' + i, count: 1 });
  });
  await expect(page.locator('.toast')).toHaveCount(5);
  const error = page.locator('.toast.err');
  await expect(error).toContainText('Ошибка остановки');
  await button(error, 'Скрыть уведомление').click();
  await expect(error).toHaveCount(0);
});
