import { test, expect, type Page } from '@playwright/test';

const board = '/#/bots/bot_forge?tab=tasks';
const draft = '修复移动端登录页布局，补上加载状态和回归测试';

async function prepareBoard(page: Page) {
  await page.goto(board);
  await expect(page.getByTestId('task-input')).toBeVisible();
  // Populate the preview only. A real mock turn will supply the streaming card.
  await page.evaluate(() => {
    const key = 'nookmoor.preview.v1';
    const data = JSON.parse(localStorage.getItem(key)!);
    const byId = (id: string) => data.tasks.find((task: { id: string }) => task.id === id);
    const review = byId('task_forge_hero');
    const failed = byId('task_forge_safari');
    review.status = 'review';
    review.createdAt = new Date(Date.now() - 20 * 3600_000).toISOString();
    review.result = '[Design notes](./README.md) — ' + review.result.repeat(12);
    review.subagents = [{ id: 'complete', status: 'done' }, { id: 'partial', status: 'cancelled' }];
    failed.title += ' · ' + 'Long title '.repeat(12);
    failed.error = 'Network error. '.repeat(35);
    failed.prompt = 'Review mobile layout. '.repeat(30);
    data.tasks.push({
      ...failed,
      id: 'short-task',
      title: 'Copy review',
      prompt: 'Copy review',
      status: 'cancelled',
      createdAt: new Date(Date.now() - 2 * 3600_000).toISOString(),
      error: null,
      subagents: [],
    });
    localStorage.setItem(key, JSON.stringify(data));
  });
  await page.reload();
  await page.getByTestId('task-input').fill(draft);
  await page.getByTestId('task-dispatch').click();
  await expect(page.getByTestId('task-card')).toHaveCount(4);
}

async function verifyGrid(page: Page) {
  const cards = page.getByTestId('task-card');
  const sizes = await cards.evaluateAll((nodes) => nodes.map((node) => {
    const box = node.getBoundingClientRect();
    const footer = node.querySelector('footer')!;
    return {
      height: (node as HTMLElement).offsetHeight,
      x: box.x,
      inset: box.bottom - footer.getBoundingClientRect().bottom,
      overflow: [node, footer, node.querySelector('header')!].some((el) => el.scrollWidth > el.clientWidth + 1),
    };
  }));
  expect(new Set(sizes.map((item) => item.x)).size).toBe(2);
  expect(new Set(sizes.map((item) => item.height)).size).toBe(1);
  for (const card of sizes) {
    expect(card.inset).toBeLessThanOrEqual(2);
    expect(card.overflow).toBe(false);
  }
  return sizes[0].height;
}

for (const [locale, colorScheme] of [['zh-CN', 'light'], ['de-DE', 'dark']] as const) {
  test.describe('Task cards · ' + locale, () => {
    test.use({ locale, colorScheme, viewport: { width: locale === 'de-DE' ? 1080 : 1230, height: 900 } });

    test('keeps rows aligned with compact previews, live counts and accessible actions', async ({ page }) => {
      await prepareBoard(page);
      const active = page.locator('[data-status="running"][data-testid="task-card"]');
      await expect(active.getByTestId('task-child-total')).toHaveText('ACP 3');
      await expect(active.getByTestId('task-live-children-running')).toHaveText(/[1-3]/);
      const initialHeight = await verifyGrid(page);
      const stop = active.locator('.task-card-state').getByTestId('task-stop');
      await stop.click();
      await expect(page.locator('.task-drawer')).toBeHidden();
      const stopped = page.getByTestId('task-card').filter({ hasText: draft });
      await expect(stopped).toHaveAttribute('data-status', 'cancelled');
      await expect(stopped.getByTestId('task-child-total')).toHaveText('ACP 3');
      await expect(stopped.getByTestId('task-live-children-running')).toHaveText('0');
      expect(await verifyGrid(page)).toBe(initialHeight);
      await expect(page.getByTestId('task-open-detail')).toHaveCount(0);
      await expect(page.locator('.task-expand-btn, .task-link-btn, .task-detail-link')).toHaveCount(0);

      const short = page.locator('[data-task-id="short-task"]');
      await expect(short.getByTestId('task-child-total')).toHaveText('ACP 0');
      const review = page.locator('[data-task-id="task_forge_hero"]');
      await expect(review.locator('header time')).toHaveCount(0);
      await expect(review.locator('footer [data-testid="task-duration"] + time')).toHaveText(/20/);
      await expect(review.getByTestId('task-child-total')).toHaveText('ACP 2');
      await expect(review.getByTestId('task-live-children-running')).toHaveText('0');
      await review.locator('.task-result-md a').first().click();
      await expect(page.locator('.task-drawer')).toBeHidden();
      await review.press('Space');
      await expect(page.locator('.task-drawer')).toBeVisible();
      await page.keyboard.press('Escape');
      await expect(page.locator('.task-drawer')).toBeHidden();
      await short.locator('.task-card-title').click();
      await expect(page.locator('.task-drawer')).toBeVisible();
    });
  });
}

test('manual completion retains the child snapshot and stops reporting running children', async ({ page }) => {
  await page.goto(board);
  await page.getByTestId('task-input').fill(draft);
  await page.getByTestId('task-dispatch').click();
  const card = page.getByTestId('task-card').filter({ hasText: draft });
  await expect(card.getByTestId('task-child-total')).toHaveText('ACP 3');
  await card.getByTestId('task-quick-complete').click();
  await page.getByTestId('task-filter-done').click();
  await expect(card.getByTestId('task-child-total')).toHaveText('ACP 3');
  await expect(card.getByTestId('task-live-children-running')).toHaveText('0');
});
