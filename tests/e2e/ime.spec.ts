import { test, expect, type Locator } from '@playwright/test';

async function checkIme(input: Locator) {
  await input.fill('1. 中文');
  // Playwright's keyboard sends a real keydown + native textarea beforeinput.
  // Model the IME lifecycle separately to cover missing isComposing flags.
  await input.dispatchEvent('compositionstart', { data: '' });
  await input.press('Enter');
  await input.press('Shift+Enter');
  await input.press('Control+Enter');
  await input.press('Meta+Enter');
  await expect(input).toHaveValue('1. 中文');

  const webkit = await input.evaluate((el) => {
    el.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true, data: '中文' }));
    const key = new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true });
    el.dispatchEvent(key);
    const edit = new InputEvent('beforeinput', {
      inputType: 'insertLineBreak', bubbles: true, cancelable: true,
    });
    el.dispatchEvent(edit);
    el.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', bubbles: true }));
    return { key: key.defaultPrevented, edit: edit.defaultPrevented };
  });
  expect(webkit).toEqual({ key: true, edit: true });
  await expect(input).toHaveValue('1. 中文');
  await input.press('Shift+Enter');
  await expect(input).toHaveValue('1. 中文\n2. ');
  await input.fill('日本語');
  await input.dispatchEvent('compositionstart');
  await input.blur();
  await input.press('Shift+Enter');
  await expect(input).toHaveValue('日本語\n');
}

test('IME confirmation does not send, continue Markdown or insert a newline in any composer', async ({ page }) => {
  await page.goto('/#/bots/bot_forge?tab=chat');
  await checkIme(page.getByTestId('bot-composer-input'));
  await expect(page.getByTestId('user-message')).toHaveCount(0);
  await page.getByTestId('tab-tasks').click();
  await checkIme(page.getByTestId('task-input'));
  await expect(page.getByTestId('task-card')).toHaveCount(1);
  await page.getByTestId('task-filter-done').click();
  await page.locator('.task-card-title').first().click();
  await checkIme(page.getByTestId('task-detail-composer-input'));
  await expect(page.locator('.task-drawer').getByTestId('user-message')).toHaveCount(1);

  await page.keyboard.press('Escape');
  await expect(page.locator('.task-drawer')).toBeHidden();
  await page.goto('/#/chat');
  await checkIme(page.getByTestId('landing-composer-input'));
  await page.getByTestId('landing-composer-input').fill('确认输入法候选后再发送');
  await page.getByTestId('landing-composer-input').press('Control+Enter');
  await expect(page.getByTestId('chat-conversation')).toBeVisible();
  await expect(page.getByTestId('user-message')).toHaveCount(1);
});

test('real Enter sends after composition ends while Shift+Enter inserts a newline', async ({ page }) => {
  await page.goto('/#/bots/bot_forge?tab=chat');
  const input = page.getByTestId('bot-composer-input');
  await input.fill('第一行');
  await input.dispatchEvent('compositionstart', { data: '' });
  await input.dispatchEvent('compositionend', { data: '行' });
  await input.dispatchEvent('keyup', { key: 'Enter' });
  await input.press('Shift+Enter');
  await expect(input).toHaveValue('第一行\n');
  await page.keyboard.type('第二行');
  await expect(input).toHaveValue('第一行\n第二行');
  await input.press('Enter');
  await expect(input).toHaveValue('');
  await expect(page.getByTestId('user-message')).toHaveCount(1);
  const message = page.getByTestId('user-message').last();
  await expect(message).toContainText('第一行');
  await expect(message).toContainText('第二行');
});

test('modal textareas keep native editing and ignore the IME confirmation break', async ({ page }) => {
  await page.goto('/#/settings');
  for (const [button, field] of [['add-model', '#profile-args'], ['new-bot-button', '#bot-protocol']]) {
    await page.getByTestId(button).click();
    const input = page.locator(field);
    await input.fill('候補');
    await input.dispatchEvent('compositionstart');
    await input.press('Enter');
    await expect(input).toHaveValue('候補');
    await input.dispatchEvent('compositionend', { data: '候補' });
    await input.dispatchEvent('keyup', { key: 'Enter' });
    await input.press('Enter');
    await expect(input).toHaveValue('候補\n');
    await page.keyboard.press('Escape');
    await expect(input).toBeHidden();
  }
});
