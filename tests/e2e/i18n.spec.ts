import { test, expect } from '@playwright/test';

test.use({ locale: 'en-GB' });

test('language selection updates the current screen, persists and can follow the OS again', async ({ page }) => {
  await page.goto('/#/settings?tab=appearance');
  const root = page.locator('html');
  const select = page.getByTestId('language-select');
  const follow = page.getByTestId('language-system');
  await expect(page.getByRole('heading', { name: 'Settings' })).toBeVisible();
  await expect(select).toHaveAccessibleName('Language');
  await expect(follow).toBeChecked();
  await expect(select.locator('option')).toHaveCount(9);

  for (const locale of ['ja', 'ko', 'fr', 'es', 'de', 'pt-BR', 'zh-TW', 'en', 'zh-CN']) {
    await select.selectOption(locale);
    await expect(root).toHaveAttribute('lang', locale);
    await expect(select).toHaveValue(locale);
    await expect(page.getByTestId('theme-dark')).not.toBeEmpty();
  }
  await expect(page.getByTestId('settings-tab-appearance')).toHaveText('外观');
  await expect(page.getByTestId('theme-system')).toHaveText('跟随系统');
  await expect(page.getByTestId('new-bot-button')).toHaveAccessibleName('新建 Bot');
  await expect(follow).not.toBeChecked();
  await page.reload();
  await expect(select).toHaveValue('zh-CN');
  await expect(root).toHaveAttribute('lang', 'zh-CN');
  await follow.press('Space');
  await expect(select).toHaveValue('en');
  await expect(root).toHaveAttribute('lang', 'en');
  await expect(page.getByTestId('new-bot-button')).toHaveAccessibleName('New bot');
  await page.reload();
  await expect(follow).toBeChecked();
});

test('a language change in another window preserves drafts and original message content', async ({ page, context }) => {
  await page.goto('/#/bots/bot_atlas?tab=chat');
  const input = page.getByTestId('bot-composer-input');
  const reply = page.getByTestId('assistant-message').first().locator('.md').first();
  await expect(page.getByTestId('tab-tasks')).toContainText('Task board');
  await expect(reply).toBeVisible();
  const original = await reply.innerText();
  const draft = 'Draft / 草稿 {name}';
  await input.fill(draft);
  const settings = await context.newPage();
  await settings.goto('/#/settings?tab=appearance');
  const language = settings.getByTestId('language-select');
  await language.selectOption('zh-CN');
  await expect(page.getByTestId('tab-tasks')).toContainText('任务面板');
  await expect(input).toHaveValue(draft);
  expect(await reply.innerText()).toBe(original);
  await page.getByTestId('new-bot-button').click();
  await page.getByTestId('bot-name-input').fill('My bot');
  await language.selectOption('en');
  await expect(page.getByTestId('bot-save')).toHaveText('Create bot');
  await expect(page.getByTestId('bot-name-input')).toHaveValue('My bot');
  await expect(input).toHaveValue(draft);
  await page.keyboard.press('Escape');
  await page.getByTestId('tab-tasks').click();
  await expect(page.getByTestId('task-filter-unfinished')).toContainText('Unfinished');
  await expect(page.getByTestId('task-dispatch')).toContainText('Assign task');
});

test('invalid saved preferences fall back to browser preferences', async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem('nookmoor.locale', 'constructor'));
  await page.goto('/#/chat');
  await expect(page.locator('html')).toHaveAttribute('lang', 'en');
  await expect(page.getByTestId('chat-landing')).toContainText('How can I help?');
});

test('a visit to Appearance keeps separate chat and task drafts in the same window', async ({ page }) => {
  await page.goto('/#/bots/bot_forge?tab=chat');
  const chat = page.getByTestId('bot-composer-input');
  const task = page.getByTestId('task-input');
  await chat.fill('Keep my unsent question');
  await page.getByTestId('tab-tasks').click();
  await task.fill('Keep my unsent task');
  await page.locator('.side-settings').click();
  await page.getByTestId('settings-tab-appearance').click();
  await page.getByTestId('language-select').selectOption('de');
  await expect(page.getByTestId('settings-tab-appearance')).toHaveText('Darstellung');
  await page.locator('.side-bot').filter({ hasText: 'Atlas' }).click();
  await expect(chat).toHaveValue('');
  await page.locator('.side-bot').filter({ hasText: 'Forge' }).click();
  await expect(chat).toHaveValue('Keep my unsent question');
  await page.getByTestId('tab-tasks').click();
  await expect(task).toHaveValue('Keep my unsent task');
  expect(await page.evaluate(() => JSON.stringify(localStorage))).not.toContain('Keep my unsent');
});
