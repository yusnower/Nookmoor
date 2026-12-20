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

async function verifyGrid(page: Page, expectedColumns: number | null = 2) {
  const cards = page.getByTestId('task-card');
  const sizes = await cards.evaluateAll((nodes) => nodes.map((node) => {
    const box = node.getBoundingClientRect();
    const footer = node.querySelector('footer')!;
    const header = node.querySelector('header')!;
    const meta = node.querySelector('.task-card-meta')!;
    const actions = node.querySelector('.task-action-group')!;
    const title = node.querySelector('.task-card-title')!;
    return {
      height: (node as HTMLElement).offsetHeight,
      x: box.x,
      inset: box.bottom - footer.getBoundingClientRect().bottom,
      overflow: [node, footer, header].some((el) => el.scrollWidth > el.clientWidth + 1),
      titleSingleLine: title.getBoundingClientRect().height <= parseFloat(getComputedStyle(title).lineHeight) + 1,
      footerGap: actions.getBoundingClientRect().left - meta.getBoundingClientRect().right,
      actionsInside: actions.getBoundingClientRect().right <= footer.getBoundingClientRect().right + 1,
    };
  }));
  if (expectedColumns !== null) expect(new Set(sizes.map((item) => item.x)).size).toBe(expectedColumns);
  expect(new Set(sizes.map((item) => item.height)).size).toBe(1);
  for (const card of sizes) {
    expect(card.inset).toBeLessThanOrEqual(2);
    expect(card.overflow).toBe(false);
    expect(card.titleSingleLine).toBe(true);
    expect(card.footerGap).toBeGreaterThanOrEqual(-1);
    expect(card.actionsInside).toBe(true);
  }
  expect(sizes[0].height).toBeLessThan(238);
  expect(sizes[0].height).toBeLessThanOrEqual(214);
  return sizes[0].height;
}

for (const [locale, colorScheme] of [['zh-CN', 'light'], ['de-DE', 'dark']] as const) {
  test.describe('Task cards · ' + locale, () => {
    test.use({ locale, colorScheme, viewport: { width: locale === 'de-DE' ? 1080 : 1230, height: 900 } });

    test('keeps rows aligned with compact previews, passive icons and footer actions', async ({ page }) => {
      await prepareBoard(page);
      const active = page.locator('[data-status="running"][data-testid="task-card"]');
      await expect(active).toBeVisible();
      const activeIcon = active.getByTestId('task-status-icon');
      await expect(activeIcon).toHaveAttribute('data-status', 'running');
      await expect(activeIcon).toHaveAccessibleName(/\S+/);
      // The header status icon is passive: clicking it neither opens the card nor stops the task.
      await activeIcon.click();
      await expect(page.locator('.task-drawer')).toBeHidden();
      await expect(page.locator('.confirm-dialog')).toBeHidden();
      await expect(active).toHaveAttribute('data-status', 'running');
      // Card-level ACP and child progress UI is gone; only the current stage remains.
      for (const testId of ['task-live-children', 'task-live-child', 'task-child-counts', 'task-child-total', 'task-live-children-running']) {
        await expect(active.getByTestId(testId)).toHaveCount(0);
      }
      const initialHeight = await verifyGrid(page);
      await expect(active.locator('[data-action="complete"]')).toHaveCount(0);
      await expect(active.locator('.task-stop-btn, .task-retry-btn')).toHaveCount(0);
      const stop = active.getByTestId('task-action-primary');
      await expect(stop).toHaveAttribute('data-action', 'stop');
      await stop.click();
      await expect(page.locator('.confirm-dialog')).toBeVisible();
      await expect(page.locator('.task-drawer')).toBeHidden();
      await expect(active).toHaveAttribute('data-status', 'running');
      await page.getByTestId('confirm-ok').click();
      await expect(page.locator('.task-drawer')).toBeHidden();
      const stopped = page.getByTestId('task-card').filter({ hasText: draft });
      await expect(stopped).toHaveAttribute('data-status', 'cancelled');
      await expect(stopped.getByTestId('task-child-total')).toHaveCount(0);
      await expect(stopped.getByTestId('task-live-children-running')).toHaveCount(0);
      await expect(stopped.getByTestId('task-action-primary')).toHaveAttribute('data-action', 'retry');
      expect(await verifyGrid(page)).toBe(initialHeight);
      await expect(page.getByTestId('task-open-detail')).toHaveCount(0);
      await expect(page.locator('.task-expand-btn, .task-link-btn, .task-detail-link')).toHaveCount(0);

      const short = page.locator('[data-task-id="short-task"]');
      await expect(short.getByTestId('task-child-total')).toHaveCount(0);
      await expect(short.getByTestId('task-action-primary')).toHaveAttribute('data-action', 'retry');
      const review = page.locator('[data-task-id="task_forge_hero"]');
      await expect(review.locator('header time')).toHaveCount(0);
      await expect(review.locator('footer [data-testid="task-duration"] + time')).toHaveText(/20/);
      await expect(review.getByTestId('task-child-total')).toHaveCount(0);
      await expect(review.getByTestId('task-live-children-running')).toHaveCount(0);
      await expect(review.getByTestId('task-status-icon')).toHaveAttribute('data-status', 'review');
      await expect(review.getByTestId('task-status-icon')).toHaveAccessibleName(/\S+/);
      await expect(review.getByTestId('status-review')).toHaveCount(0);
      const reviewPrimary = review.getByTestId('task-action-primary');
      await expect(reviewPrimary).toHaveAttribute('data-action', 'complete');
      await expect(reviewPrimary).toBeVisible();
      await expect(reviewPrimary.locator('.tabler-icon-flag')).toHaveCount(1);
      await expect(reviewPrimary.locator('.tabler-icon-check')).toHaveCount(0);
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

test.describe('Task card created time tooltip', () => {
  test.use({ locale: 'zh-CN' });

  test('shows the full local datetime with year and seconds on hover and keyboard focus', async ({ page }) => {
    await prepareBoard(page);
    const review = page.locator('[data-task-id="task_forge_hero"]');
    const time = review.locator('footer time.task-card-time');
    await expect(time).toBeVisible();
    await expect(time).not.toHaveAttribute('title', /.*/);
    const createdAt = await time.getAttribute('dateTime');
    expect(createdAt).toBeTruthy();
    const expected = await page.evaluate((iso) => new Intl.DateTimeFormat('zh-CN', {
      year: 'numeric',
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
      hour12: false,
    }).format(new Date(iso!)), createdAt);
    expect(expected).toMatch(/\d{4}/);
    expect(expected).toMatch(/\d{2}:\d{2}:\d{2}/);

    const base = (await time.boundingBox())!;
    await time.hover();
    const tooltip = page.getByRole('tooltip');
    await expect(tooltip).toBeVisible();
    await expect(tooltip).toContainText(expected);
    expect(await time.boundingBox()).toEqual(base);
    await page.mouse.move(8, 8);
    await expect(tooltip).toBeHidden();

    await time.focus();
    await expect(tooltip).toBeVisible();
    await expect(tooltip).toContainText(expected);
    expect(await time.boundingBox()).toEqual(base);
    await expect(page.locator('.task-drawer')).toBeHidden();
  });
});

test.describe('Task cards · narrow dark German layout', () => {
  test.use({ locale: 'de-DE', colorScheme: 'dark', viewport: { width: 820, height: 900 } });

  test('long labels and a narrow column never overflow the header or footer', async ({ page }) => {
    await prepareBoard(page);
    await verifyGrid(page, null);
    const first = page.getByTestId('task-card').first();
    await expect(first.getByTestId('task-action-menu')).toBeVisible();
    await first.getByTestId('task-action-menu').click();
    await expect(page.getByTestId('task-action-append')).toBeVisible();
    await page.keyboard.press('Escape');
  });

  test('keeps the task composer toolbar and dispatch button inside the composer', async ({ page }) => {
    await page.goto(board);
    const composer = page.getByTestId('task-composer');
    await expect(composer).toBeVisible();
    const measure = () => composer.evaluate((root) => {
      const rect = (selector: string) => {
        const box = root.querySelector(selector)!.getBoundingClientRect();
        return {
          left: box.left,
          right: box.right,
          width: box.width,
          height: box.height,
          top: box.top,
          bottom: box.bottom,
        };
      };
      const barEl = root.querySelector('.task-composer-bar')!;
      const label = root.querySelector('.model-selector-label')!;
      const quotaEl = root.querySelector('[data-testid="composer-quota"]')!;
      const rootBox = root.getBoundingClientRect();
      return {
        bar: rect('.task-composer-bar'),
        send: rect('.task-composer-send'),
        quota: rect('[data-testid="composer-quota"]'),
        selector: rect('[data-testid="model-selector"]'),
        dispatch: rect('[data-testid="task-dispatch"]'),
        barOverflow: barEl.scrollWidth > barEl.clientWidth + 1,
        composerOverflow: root.scrollWidth > root.clientWidth + 1,
        labelTruncated: label.scrollWidth > label.clientWidth + 1,
        quotaOverflow: quotaEl.scrollWidth > quotaEl.clientWidth + 1,
        composerRight: rootBox.right,
      };
    });

    const narrow = await measure();
    expect(narrow.bar.height).toBe(36);
    expect(narrow.dispatch.height).toBe(36);
    expect(narrow.barOverflow).toBe(false);
    expect(narrow.composerOverflow).toBe(false);
    expect(narrow.dispatch.left).toBeGreaterThanOrEqual(narrow.bar.left - 0.5);
    expect(narrow.dispatch.right).toBeLessThanOrEqual(narrow.bar.right + 0.5);
    expect(narrow.send.right).toBeLessThanOrEqual(narrow.bar.right + 0.5);
    expect(narrow.quota.left).toBeGreaterThanOrEqual(narrow.bar.left - 0.5);
    expect(narrow.dispatch.right).toBeLessThan(narrow.composerRight);
    expect(narrow.quotaOverflow).toBe(false);
    expect(narrow.labelTruncated).toBe(true);
    await expect(composer.getByTestId('composer-quota')).toContainText(/Noch 40\s?%/);
    await expect(composer.getByTestId('composer-quota')).toContainText('4 T.');
    const input = page.getByTestId('task-input');
    await input.fill('Aufgabe im schmalen Fenster');
    await expect(page.getByTestId('task-dispatch')).toBeEnabled();
    await expect(page.getByTestId('task-dispatch')).toBeInViewport();
    await input.fill('');

    // Normal desktop width keeps the model name untruncated and the toolbar right-aligned.
    await page.setViewportSize({ width: 1440, height: 900 });
    const wide = await measure();
    expect(wide.bar.height).toBe(36);
    expect(wide.dispatch.height).toBe(36);
    expect(wide.barOverflow).toBe(false);
    expect(wide.composerOverflow).toBe(false);
    expect(wide.dispatch.left).toBeGreaterThanOrEqual(wide.bar.left - 0.5);
    expect(wide.dispatch.right).toBeLessThanOrEqual(wide.bar.right + 0.5);
    expect(wide.send.right).toBeLessThanOrEqual(wide.bar.right + 0.5);
    expect(wide.dispatch.right).toBeLessThan(wide.composerRight);
    expect(wide.labelTruncated).toBe(false);
    expect(wide.bar.right - wide.send.right).toBeLessThanOrEqual(1);
  });
});
