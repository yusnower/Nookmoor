import { test, expect, type Page } from '@playwright/test';

test.use({ locale: 'zh-CN' });

const MOD_ENTER = process.platform === 'darwin' ? 'Meta+Enter' : 'Control+Enter';

async function waitForTurn(page: Page, composerTestId: string) {
  const composer = page.locator(`[data-testid="${composerTestId}"]`);
  await expect(composer).not.toHaveClass(/is-running/, { timeout: 20_000 });
}

test.describe('Nookmoor desktop workspace (browser preview engine)', () => {
  test('Bots → task panel: unfinished by default, auto-approved tasks and follow-up chat', async ({ page }) => {
    await page.goto('/');
    await expect(page).toHaveURL(/#\/bots\/bot_forge\?tab=chat/);
    await expect(page.locator('.brand-word')).toHaveText('Nookmoor');
    await expect(page.locator('.side-bot')).toHaveCount(3);
    await expect(page.getByTestId('bot-header')).toContainText('Forge');

    await page.getByTestId('tab-tasks').click();
    await expect(page.getByTestId('task-board')).toBeVisible();
    // Default view only shows unfinished tasks: the error card is visible, the done card is hidden.
    await expect(page.getByTestId('task-filter-unfinished')).toHaveAttribute('aria-selected', 'true');
    await expect(page.getByTestId('task-filter-unfinished')).toContainText('1');
    await expect(page.getByTestId('task-filter-done')).toContainText('1');
    await expect(page.getByTestId('task-grid').locator('[data-testid="task-card"]')).toHaveCount(1);
    await expect(page.locator('[data-task-id="task_forge_safari"]')).toHaveAttribute('data-status', 'error');
    await expect(page.locator('[data-task-id="task_forge_hero"]')).toHaveCount(0);

    // Cards stay above; the taller new-task composer docks at the bottom.
    const gridBox = await page.getByTestId('task-grid').boundingBox();
    const taskComposer = page.getByTestId('task-board-composer');
    const composerBox = await taskComposer.boundingBox();
    expect(gridBox && composerBox && composerBox.y).toBeGreaterThan(gridBox?.y ?? 0);
    const taskInputBox = await page.getByTestId('task-input').boundingBox();
    expect(taskInputBox?.height ?? 0).toBeGreaterThanOrEqual(64);
    // The old leading icon is gone and the selected agent's quota bar sits on the left.
    await expect(taskComposer.locator('.task-composer-icon')).toHaveCount(0);
    await expect(taskComposer.getByTestId('composer-quota')).toContainText('60%');
    const taskQuotaBox = await taskComposer.getByTestId('composer-quota').boundingBox();
    const taskSelectorBox = await taskComposer.getByTestId('model-selector').boundingBox();
    expect(taskQuotaBox && taskSelectorBox && taskQuotaBox.x).toBeLessThan(taskSelectorBox?.x ?? 0);

    // Whole card opens the task conversation drawer; done cards live under 已完成.
    await page.getByTestId('task-filter-done').click();
    await expect(page.getByTestId('task-card')).toHaveCount(1);
    const heroCard = page.locator('[data-task-id="task_forge_hero"]');
    await expect(heroCard).toContainText('已完成首页 Hero 区域的响应式重构');
    await heroCard.locator('.task-card-body').click({ position: { x: 120, y: 54 } });
    await expect(page.locator('.task-drawer')).toBeVisible();
    await expect(page.locator('.task-drawer')).toContainText('重构首页 Hero 区域的响应式布局');
    const drawer = page.locator('.task-drawer');
    await expect(drawer.getByTestId('user-message')).toHaveCount(1);
    await expect(drawer.getByTestId('assistant-message')).toHaveCount(1);
    await expect(drawer.getByTestId('assistant-message')).toContainText('已完成首页 Hero 区域的响应式重构');
    // File paths mentioned in the summary are clickable and stay inside the drawer.
    await expect(drawer.getByTestId('markdown-inline-link').first()).toBeVisible();
    await drawer.getByTestId('markdown-inline-link').first().click();
    await expect(drawer.getByTestId('assistant-message')).toHaveCount(1);

    // Finished tasks keep their conversation and accept follow-up messages
    const detailInput = page.getByTestId('task-detail-composer-input');
    await detailInput.fill('分析这次改动的结果摘要');
    await detailInput.press('Enter');
    await expect(detailInput).toHaveValue('分析这次改动的结果摘要\n');
    await expect(drawer.getByTestId('user-message')).toHaveCount(1);
    await detailInput.fill('分析这次改动的结果摘要');
    await detailInput.press(MOD_ENTER);
    await expect(drawer.getByTestId('user-message')).toHaveCount(2);
    const followUpUser = drawer.getByTestId('user-message').last();
    await expect(followUpUser).toContainText('分析这次改动的结果摘要');
    await expect(followUpUser).not.toContainText('Nookmoor Bot 执行上下文');
    await expect(drawer.getByTestId('assistant-message')).toHaveCount(2, { timeout: 15_000 });
    await waitForTurn(page, 'task-detail-composer');
    await expect(drawer.getByTestId('assistant-message').last()).toContainText('结果摘要');
    await expect(drawer.getByTestId('assistant-message').last()).not.toContainText('Nookmoor Bot 执行上下文');
    await expect(drawer.getByTestId('task-drawer-complete')).toBeVisible();
    await drawer.getByTestId('task-drawer-complete').click();
    await expect(drawer.getByTestId('task-drawer-complete')).toHaveCount(0);
    await page.keyboard.press('Escape');
    await expect(page.locator('.task-drawer')).toBeHidden();
    await expect(heroCard).toHaveAttribute('data-status', 'done');
    await expect(heroCard).toContainText('结果摘要');

    // Markdown list continuation increments ordered items on Enter without dispatching.
    const taskInput = page.getByTestId('task-input');
    await taskInput.fill('1. 第一步');
    await taskInput.press('Enter');
    await expect(taskInput).toHaveValue('1. 第一步\n2. ');
    await page.keyboard.type('第二步');
    await expect(taskInput).toHaveValue('1. 第一步\n2. 第二步');
    await expect(page.getByTestId('task-card')).toHaveCount(1);

    // Dispatch a new task → Enter only inserts a newline; the task runs without any permission card.
    await taskInput.fill('修复登录页在移动端的按钮遮挡问题，并补上加载状态');
    await taskInput.press('Enter');
    await expect(taskInput).toHaveValue('修复登录页在移动端的按钮遮挡问题，并补上加载状态\n');
    await expect(page.getByTestId('task-card')).toHaveCount(1);
    await taskInput.fill('修复登录页在移动端的按钮遮挡问题，并补上加载状态');
    await page.getByTestId('task-dispatch').click();
    await expect(page.getByTestId('task-filter-unfinished')).toHaveAttribute('aria-selected', 'true');

    const newCard = page
      .locator('[data-testid="task-card"]')
      .filter({ hasText: '修复登录页在移动端的按钮遮挡问题' });
    await expect(newCard).toBeVisible();
    await expect(page.getByTestId('permission-card')).toHaveCount(0);
    await expect(page.getByTestId('task-filter-approval')).toContainText('0');
    await expect(page.locator('.side-bot.active')).not.toContainText('待确认');
    // The title is generated by the agent (not just a truncated prompt prefix).
    await expect(newCard.locator('.task-card-title')).toHaveText('修复移动端登录页问题', { timeout: 8_000 });
    await expect(
      page.locator('.mantine-Notification-root').filter({ hasText: 'Forge 的任务待验收' }),
    ).toContainText('修复移动端登录页问题', { timeout: 20_000 });
    await expect(page.getByTestId('permission-card')).toHaveCount(0);

    // A finished agent run waits for the user to review and confirm completion.
    await expect(newCard).toHaveAttribute('data-status', 'review', { timeout: 20_000 });
    await expect(newCard).toContainText('已完成任务');
    await expect(newCard.getByTestId('task-review-note')).toContainText('请检查结果后确认完成');
    await expect(page.getByTestId('task-filter-done')).toContainText('1');
    await newCard.getByTestId('task-confirm-complete').click();
    await expect(page.getByTestId('task-filter-done')).toContainText('2');
    await expect(page.getByTestId('task-grid').locator('[data-testid="task-card"]')).toHaveCount(1);
    await page.getByTestId('task-filter-done').click();
    await expect(page.getByTestId('task-card')).toHaveCount(2);
    const completedCard = page
      .locator('[data-testid="task-card"]')
      .filter({ hasText: '修复登录页在移动端的按钮遮挡问题' });
    await expect(completedCard).toHaveAttribute('data-status', 'done');
    await expect(completedCard.locator('.task-card-title')).toHaveText('修复移动端登录页问题');
    await expect(completedCard).toContainText('已完成任务');
    await expect(completedCard).toContainText('验证');

    // Filters and counts update
    await page.getByTestId('task-filter-error').click();
    await expect(page.getByTestId('task-card')).toHaveCount(1);
    await page.getByTestId('task-filter-unfinished').click();
    await expect(page.getByTestId('task-card')).toHaveCount(1);
    await expect(page.locator('[data-task-id="task_forge_safari"]')).toBeVisible();
  });

  test('Bot chat: streamed reply with project memory, stop button and expandable activity', async ({ page }) => {
    await page.goto('/#/bots/bot_atlas?tab=chat');
    await expect(page.getByTestId('assistant-message')).toHaveCount(1);
    await expect(page.getByTestId('bot-composer-input')).toBeVisible();

    // Single hierarchical model selector sits at the right of the composer; quota bar on the left.
    const composer = page.getByTestId('bot-composer');
    await expect(composer.getByTestId('composer-quota')).toContainText('60%');
    const composerQuotaBox = await composer.getByTestId('composer-quota').boundingBox();
    const composerSelectorBox = await composer.getByTestId('model-selector').boundingBox();
    expect(composerQuotaBox && composerSelectorBox && composerQuotaBox.x).toBeLessThan(
      composerSelectorBox?.x ?? 0,
    );
    const selector = composer.getByTestId('model-selector');
    await expect(selector).toContainText('OpenCode · 标准');
    await selector.click();
    await page.getByTestId('model-agent-profile_opencode').hover();
    await page.locator('[data-testid="model-option"][data-model-id="demo-2.5-pro"]').click();
    await expect(selector).toContainText('OpenCode · 增强');
    await page.keyboard.press('Escape');

    // Model weight lives in the same hierarchical picker
    await selector.click();
    await page.getByTestId('model-agent-profile_opencode').hover();
    await page.locator('[data-testid="weight-option"][data-weight-id="high"]').click();
    await expect(selector).toContainText('OpenCode · 增强 · High');
    await page.keyboard.press('Escape');

    const botInput = page.getByTestId('bot-composer-input');
    await botInput.fill('结合项目资料，现在最值得验证的假设是什么？');
    await botInput.press('Enter');
    await expect(botInput).toHaveValue('结合项目资料，现在最值得验证的假设是什么？\n');
    await expect(page.getByTestId('user-message')).toHaveCount(1);
    await botInput.fill('结合项目资料，现在最值得验证的假设是什么？');
    await botInput.press(MOD_ENTER);

    // Streaming state
    await expect(page.getByTestId('user-message')).toHaveCount(2);
    await expect(composer.getByTestId('stop-button')).toBeVisible();
    await expect(page.getByTestId('user-message').last()).toContainText('结合项目资料，现在最值得验证的假设是什么？');
    await expect(page.getByTestId('user-message').last()).not.toContainText('Nookmoor Bot 执行上下文');
    await expect(page.getByTestId('assistant-message')).toHaveCount(2, { timeout: 10_000 });
    await waitForTurn(page, 'bot-composer');

    const lastAssistant = page.getByTestId('assistant-message').last();
    await expect(lastAssistant).toContainText('最值得先验证的是这个假设');
    await expect(lastAssistant).toContainText('对资料锁定的顾虑');
    await expect(lastAssistant).toContainText('OpenCode 增强');
    await expect(selector).toContainText('OpenCode · 增强 · High');

    // Expand activity: reasoning and steps are available on demand, plan is gone
    await lastAssistant.locator('.activity-summary').click();
    await expect(lastAssistant.locator('.activity-body')).toContainText('思考过程');
    await expect(lastAssistant.locator('.activity-body')).toContainText('读取 AGENTS.md 与项目结构');
    await expect(lastAssistant.locator('.activity-body')).toContainText('检索项目记忆与相关资料');
    await expect(page.locator('.plan-list')).toHaveCount(0);
  });

  test('Bot chat: send a follow-up while the agent is still running', async ({ page }) => {
    await page.goto('/#/bots/bot_atlas?tab=chat');
    await expect(page.getByTestId('user-message')).toHaveCount(1);
    await expect(page.getByTestId('assistant-message')).toHaveCount(1);
    const composer = page.getByTestId('bot-composer');
    const botInput = page.getByTestId('bot-composer-input');

    await botInput.fill('结合项目资料，现在最值得验证的假设是什么？');
    await botInput.press(MOD_ENTER);
    await expect(page.getByTestId('user-message')).toHaveCount(2);
    await expect(composer.getByTestId('stop-button')).toBeVisible();
    await expect(composer.getByTestId('send-button')).toBeVisible();

    // Send again without pressing stop: the user message is appended immediately and the
    // queued follow-up turn starts automatically after the active one.
    await botInput.fill('再补充：优先最小成本验证');
    await botInput.press(MOD_ENTER);
    await expect(page.getByTestId('user-message')).toHaveCount(3);
    await expect(page.getByTestId('user-message').last()).toContainText('再补充：优先最小成本验证');
    await expect(composer.getByTestId('send-button')).toBeVisible();
    await expect(page.getByTestId('assistant-message')).toHaveCount(3, { timeout: 20_000 });
    await waitForTurn(page, 'bot-composer');

    await expect(page.getByTestId('assistant-message').nth(1)).toContainText('最值得先验证的是这个假设');
    await expect(page.getByTestId('assistant-message').last()).toContainText('再补充：优先最小成本验证');
  });

  test('Suggested bot prompt fills the composer, sends, and tabs stay mounted', async ({ page }) => {
    await page.goto('/#/bots/bot_forge?tab=chat');
    await expect(page.getByTestId('bot-chat-empty')).toBeVisible();
    await expect(page.getByTestId('bot-suggestion')).toHaveCount(3);
    await page.getByTestId('bot-suggestion').first().click();
    await expect(page.getByTestId('bot-composer-input')).toHaveValue(/梳理这个项目的目录结构/);
    await page.getByTestId('bot-composer-input').press(MOD_ENTER);
    await expect(page.getByTestId('assistant-message')).toHaveCount(1, { timeout: 10_000 });
    await waitForTurn(page, 'bot-composer');
    await expect(page.getByTestId('assistant-message').last()).toContainText('资料 + 产出');

    // Switching tabs keeps the bot page mounted and marks the tab active
    await page.getByTestId('tab-tasks').click();
    await expect(page.getByTestId('task-board')).toBeVisible();
    await expect(page).toHaveURL(/tab=tasks/);
  });

  test('Global chat: landing → new conversation → config menu → follow-up', async ({ page }) => {
    await page.goto('/#/chat');
    await expect(page.getByTestId('chat-landing')).toBeVisible();
    await expect(page.getByTestId('chat-suggestion')).toHaveCount(4);

    // A brand-new chat can pick its agent and model before the first message
    const landingComposer = page.getByTestId('landing-composer');
    const landingSelector = landingComposer.getByTestId('model-selector');
    await expect(landingSelector).toContainText('OpenCode · 标准 · Default');
    await expect(landingComposer.getByTestId('composer-quota')).toContainText('60%');
    await landingSelector.click();
    await page.getByTestId('model-agent-profile_codex').hover();
    await expect(page.getByTestId('model-quota-strip')).toContainText('5 小时 42%');
    await page.locator('[data-testid="model-option"][data-model-id="gpt-5-codex"]').click();
    await expect(landingSelector).toContainText('Codex · GPT-5 Codex · Medium');
    await expect(landingComposer.getByTestId('composer-quota')).toContainText('68%');
    await expect(landingComposer.getByTestId('composer-quota')).toHaveAttribute('data-profile-id', 'profile_codex');
    await page.keyboard.press('Escape');

    // Pick model weight alongside the model before the first message
    await landingSelector.click();
    await page.getByTestId('model-agent-profile_codex').hover();
    await page.locator('[data-testid="weight-option"][data-weight-id="xhigh"]').click();
    await expect(landingSelector).toContainText('Codex · GPT-5 Codex · Xhigh');
    await page.keyboard.press('Escape');

    await page.getByTestId('chat-suggestion').nth(1).click();
    await expect(landingComposer.getByTestId('landing-composer-input')).toHaveValue(/Tauri 2 和 Electron/);
    await landingComposer.getByTestId('send-button').click();

    await expect(page).toHaveURL(/#\/chat\/conv_/, { timeout: 8_000 });
    await expect(page.getByTestId('user-message')).toHaveCount(1);
    await expect(page.getByTestId('assistant-message')).toHaveCount(1, { timeout: 10_000 });
    await waitForTurn(page, 'chat-composer');
    const firstAssistant = page.getByTestId('assistant-message').last();
    await expect(firstAssistant).toContainText('优先推荐 Tauri 2');
    await expect(firstAssistant).toContainText('GPT-5 Codex');
    await expect(page.getByTestId('chat-composer').getByTestId('model-selector')).toContainText(
      'Codex · GPT-5 Codex · Xhigh',
    );

    // Sidebar gets the new conversation on top
    await expect(page.locator('.side-chat').first()).toContainText('我们在做一个桌面端');

    // Switch agent + model from the same hierarchical selector
    const chatSelector = page.getByTestId('chat-composer').getByTestId('model-selector');
    await chatSelector.click();
    await page.getByTestId('model-agent-profile_opencode').hover();
    await page.locator('[data-testid="model-option"][data-model-id="demo-2.5-pro"]').click();
    await expect(chatSelector).toContainText('OpenCode · 增强 · Default');
    await page.keyboard.press('Escape');

    await chatSelector.click();
    await page.getByTestId('model-agent-profile_opencode').hover();
    await page.locator('[data-testid="weight-option"][data-weight-id="high"]').click();
    await expect(chatSelector).toContainText('OpenCode · 增强 · High');
    await page.keyboard.press('Escape');

    // Follow-up message in the same conversation
    await page.getByTestId('chat-composer-input').fill('如果团队完全没有 Rust 经验呢？');
    await page.getByTestId('chat-composer-input').press(MOD_ENTER);
    await expect(page.getByTestId('user-message')).toHaveCount(2);
    await expect(page.getByTestId('assistant-message')).toHaveCount(2, { timeout: 10_000 });
    await waitForTurn(page, 'chat-composer');
    await expect(page.getByTestId('assistant-message').last()).toContainText('OpenCode 增强');
    await expect(chatSelector).toContainText('OpenCode · 增强 · High');

    // Rename title inline: Enter does not save; use the explicit save button.
    await page.getByTestId('chat-title').click();
    const titleInput = page.locator('.chat-title-input');
    await titleInput.fill('桌面框架选型讨论');
    await titleInput.press('Enter');
    await expect(titleInput).toBeVisible();
    await expect(page.locator('.side-chat').first()).not.toContainText('桌面框架选型讨论');
    await page.getByRole('button', { name: '保存标题' }).click();
    await expect(page.getByTestId('chat-title')).toContainText('桌面框架选型讨论');
    await expect(page.locator('.side-chat').first()).toContainText('桌面框架选型讨论');

    // New chat returns to landing
    await page.getByTestId('chat-new').click();
    await expect(page.getByTestId('chat-landing')).toBeVisible();
  });

  test('Task board: quick complete marks a task done directly and stops active runs', async ({ page }) => {
    await page.goto('/#/bots/bot_forge?tab=tasks');
    const errorCard = page.locator('[data-task-id="task_forge_safari"]');
    await expect(errorCard).toHaveAttribute('data-status', 'error');
    await expect(page.getByTestId('task-card')).toHaveCount(1);
    await errorCard.getByTestId('task-quick-complete').click();
    // Completing removes the card from the default unfinished view.
    await expect(page.getByTestId('task-empty')).toContainText('暂时没有未完成的任务');
    await expect(page.getByTestId('task-filter-done')).toContainText('2');
    await page.getByRole('button', { name: '查看已完成任务' }).click();
    await expect(page.getByTestId('task-filter-done')).toHaveAttribute('aria-selected', 'true');
    const doneSafari = page.locator('[data-task-id="task_forge_safari"]');
    await expect(doneSafari).toHaveAttribute('data-status', 'done');
    await expect(doneSafari).toContainText('已直接完成。');
    await expect(doneSafari.getByTestId('task-quick-complete')).toHaveCount(0);
    await expect(page.locator('.task-drawer')).toBeHidden();
    await doneSafari.locator('.task-card-body').click({ position: { x: 120, y: 54 } });
    const drawer = page.locator('.task-drawer');
    await expect(drawer).toBeVisible();
    await expect(drawer.getByTestId('assistant-message').last()).toContainText('已直接完成。');
    await page.keyboard.press('Escape');
    await expect(page.locator('.task-drawer')).toBeHidden();

    // Quick completing a running task stops its active run and stays done.
    await page.getByTestId('task-input').fill('修复登录页在移动端的按钮遮挡问题');
    await page.getByTestId('task-dispatch').click();
    const activeCard = page
      .locator('[data-testid="task-card"]')
      .filter({ hasText: '修复登录页在移动端的按钮遮挡问题' });
    await expect(activeCard).toBeVisible();
    await expect(activeCard.getByTestId('task-quick-complete')).toBeVisible();
    await activeCard.getByTestId('task-quick-complete').click();
    await expect(page.getByTestId('task-filter-unfinished')).toHaveAttribute('aria-selected', 'true');
    await expect(page.getByTestId('task-empty')).toContainText('暂时没有未完成的任务');
    await expect(page.getByTestId('task-filter-done')).toContainText('3');
    await page.getByTestId('task-filter-done').click();
    const doneManual = page
      .locator('[data-testid="task-card"]')
      .filter({ hasText: '修复登录页在移动端的按钮遮挡问题' });
    await expect(doneManual).toHaveAttribute('data-status', 'done');
    await expect(doneManual).toContainText('已直接完成。');
    await page.waitForTimeout(800);
    await expect(doneManual).toHaveAttribute('data-status', 'done');
    await expect(doneManual).toContainText('已直接完成。');
  });

  test('Cancel a running task, then retry, auto-approve and confirm review', async ({ page }) => {
    await page.goto('/#/bots/bot_forge?tab=tasks');
    const errorCard = page.locator('[data-task-id="task_forge_safari"]');
    await expect(errorCard).toHaveAttribute('data-status', 'error');

    // Retry runs immediately with auto-approved permissions; stop it from the footer.
    await errorCard.getByTestId('task-retry').click();
    await expect(errorCard).toHaveAttribute('data-status', 'running', { timeout: 5000 });
    await expect(errorCard.locator('.task-stop-btn')).toBeVisible();
    await expect(page.getByTestId('permission-card')).toHaveCount(0);
    await errorCard.locator('.task-stop-btn').click();
    await expect(errorCard).toHaveAttribute('data-status', 'cancelled', { timeout: 10_000 });
    await expect(errorCard).toContainText('任务已停止');

    // Retry again → auto-approved and finishes into review; the user confirms completion.
    await errorCard.getByTestId('task-retry').click();
    await expect(page.getByTestId('permission-card')).toHaveCount(0);
    await expect(errorCard).toHaveAttribute('data-status', 'review', { timeout: 20_000 });
    await expect(page.getByTestId('task-filter-done')).toContainText('1');
    await errorCard.getByTestId('task-confirm-complete').click();
    await expect(page.getByTestId('task-filter-done')).toContainText('2');
    await page.getByTestId('task-filter-done').click();
    const doneCard = page.locator('[data-task-id="task_forge_safari"]');
    await expect(doneCard).toHaveAttribute('data-status', 'done');
    await expect(doneCard).toContainText('已完成任务');
    await doneCard.locator('.task-card-body').click({ position: { x: 120, y: 54 } });
    await expect(page.locator('.task-drawer')).toBeVisible();
    const drawer = page.locator('.task-drawer');
    await expect(drawer.getByTestId('user-message')).toHaveCount(3);
    await expect(drawer.getByTestId('assistant-message')).toHaveCount(3);
    await expect(drawer.getByTestId('assistant-message').last()).toContainText('已完成任务');
  });

  test('Running task shows child ACP progress on the card and simple ACP logs in the drawer', async ({ page }) => {
    await page.goto('/#/bots/bot_forge?tab=tasks');
    await page.getByTestId('task-input').fill('修复登录页在移动端的按钮遮挡问题，并补上加载状态');
    await page.getByTestId('task-dispatch').click();

    const card = page
      .locator('[data-testid="task-card"]')
      .filter({ hasText: '修复登录页在移动端的按钮遮挡问题' });
    await expect(card).toBeVisible();
    await expect(card.getByTestId('task-live')).toBeVisible();
    const children = card.getByTestId('task-live-children');
    await expect(children).toBeVisible({ timeout: 5_000 });
    await expect(card.getByTestId('task-child-counts')).toHaveAccessibleName(/已派发 3 个子 ACP/);
    // Only in-progress children are shown, max 2 at a time.
    await expect(card.getByTestId('task-live-child')).toHaveCount(2);
    await expect(card.getByTestId('task-live-child').first()).toContainText(/代码检索|实现改动|构建验证/);

    // Open the drawer while the task is running: messages is the default view.
    await card.locator('.task-card-title').click();
    const drawer = page.locator('.task-drawer');
    await expect(drawer).toBeVisible();
    await expect(drawer.getByTestId('task-drawer-tab-messages')).toHaveAttribute('aria-selected', 'true');
    await expect(drawer.getByTestId('task-acp-view')).toHaveCount(0);
    await expect(drawer.getByTestId('user-message')).toHaveCount(1);

    // Switch to ACP logs: shows how many ACPs are running and simple logs.
    await drawer.getByTestId('task-drawer-tab-agents').click();
    await expect(drawer.getByTestId('task-drawer-tab-agents')).toHaveAttribute('aria-selected', 'true');
    await expect(drawer.getByTestId('task-acp-view')).toBeVisible();
    await expect(drawer.getByTestId('task-acp-running-summary')).toContainText(/[1-4] 个 ACP 正在运行/);
    await expect(drawer.getByTestId('task-acp-main')).toContainText('主 ACP');
    await expect(drawer.getByTestId('task-acp-main')).toContainText('状态：运行中');
    await expect(drawer.getByTestId('task-acp-child')).toHaveCount(3);
    await expect(drawer.getByTestId('task-acp-child').first()).toContainText('子 ACP');
    await expect(drawer.getByTestId('task-acp-child').first()).toContainText('已派出子 ACP');

    // Switching back to messages restores the normal conversation view.
    await drawer.getByTestId('task-drawer-tab-messages').click();
    await expect(drawer.getByTestId('user-message')).toHaveCount(1);
    await page.keyboard.press('Escape');
    await expect(page.locator('.task-drawer')).toBeHidden();

    // The completed run still waits for explicit user confirmation.
    await expect(card).toHaveAttribute('data-status', 'review', { timeout: 20_000 });
  });

  test('Per-agent concurrency limit queues excess tasks and allows cancelling a queued task', async ({ page }) => {
    await page.goto('/#/settings?tab=models');
    const opencodeCard = page.locator('[data-profile-id="profile_opencode"]');
    const concurrencyInput = opencodeCard.getByTestId('model-concurrency-input');
    await expect(concurrencyInput).toHaveValue('5');
    // Inline stepper left of 用量: click the down chevron to reduce 5 → 1.
    for (const value of ['4', '3', '2', '1']) {
      await opencodeCard.getByTestId('model-concurrency-down').click();
      await expect(concurrencyInput).toHaveValue(value);
    }
    await expect(opencodeCard.getByTestId('model-concurrency-down')).toBeVisible();
    const concurrencyBox = await opencodeCard.getByTestId('model-concurrency-input').boundingBox();
    const usageBox = await opencodeCard.getByTestId('model-usage').boundingBox();
    expect(concurrencyBox && usageBox && concurrencyBox.x).toBeLessThan(usageBox?.x ?? 0);

    await page.goto('/#/bots/bot_forge?tab=tasks');
    const taskInput = page.getByTestId('task-input');
    await taskInput.fill('修复登录页在移动端的按钮遮挡问题，并补上加载状态');
    await page.getByTestId('task-dispatch').click();
    const firstCard = page
      .locator('[data-testid="task-card"]')
      .filter({ hasText: '修复登录页在移动端的按钮遮挡问题' });
    await expect(firstCard).toBeVisible();
    await expect(firstCard).toHaveAttribute('data-status', 'running', { timeout: 5_000 });

    await taskInput.fill('梳理用户访谈里的核心痛点');
    await page.getByTestId('task-dispatch').click();
    const secondCard = page.locator('[data-testid="task-card"]').filter({ hasText: '梳理用户访谈里的核心痛点' });
    await expect(secondCard).toBeVisible();
    await expect(secondCard).toHaveAttribute('data-status', 'queued');
    await expect(secondCard).toContainText('排队中');
    await expect(secondCard.getByTestId('task-live-children')).toHaveCount(0);
    await expect(secondCard.locator('.task-stop-btn')).toBeVisible();
    await secondCard.locator('.task-stop-btn').click();
    await expect(secondCard).toHaveAttribute('data-status', 'cancelled', { timeout: 5_000 });

    // The first task keeps its slot and still needs explicit user confirmation.
    await expect(firstCard).toHaveAttribute('data-status', 'review', { timeout: 20_000 });
    await expect(firstCard.getByTestId('task-confirm-complete')).toBeVisible();
  });

  test('Sidebar quota button opens a minimal per-agent quota popover instead of the old runtime badge', async ({ page }) => {
    await page.goto('/');
    const footer = page.locator('.sidebar-footer');
    await expect(footer).not.toContainText('ACP 就绪');
    const button = page.getByTestId('sidebar-quota-button');
    await expect(button).toBeVisible();
    await button.click();
    const popover = page.getByTestId('sidebar-quota-popover');
    await expect(popover).toBeVisible();
    const opencode = popover.getByTestId('sidebar-quota-profile_opencode');
    await expect(opencode).toContainText('OpenCode');
    await expect(opencode).toContainText('周 60%');
    const codex = popover.getByTestId('sidebar-quota-profile_codex');
    await expect(codex).toContainText('Codex');
    await expect(codex).toContainText('5 小时 42%');
    await expect(codex).toContainText('周 68%');
    // Minimal popover: no long explanatory paragraphs.
    await expect(popover).not.toContainText('说明');
    await button.click();
    await expect(popover).toBeHidden();
  });

  test('Create, edit and delete a project-bound Bot', async ({ page }) => {
    await page.goto('/#/bots/bot_atlas?tab=chat');
    await expect(page.locator('.side-bot')).toHaveCount(3);

    await page.getByTestId('new-bot-button').click();
    await expect(page.getByTestId('bot-modal')).toBeVisible();
    await expect(page.getByTestId('bot-protocol-input')).toHaveValue(/必要时说明关键假设与取舍/);
    await expect(page.getByTestId('bot-protocol-input')).not.toHaveValue(/先请求授权/);
    await page.getByTestId('bot-name-input').fill('Nova');
    await page.getByTestId('bot-role-input').fill('发布与测试助手');
    await page.getByTestId('bot-project-input').fill('~/Nookmoor/muse-studio');
    await page.getByTestId('bot-project-input').blur();
    await expect(page.getByTestId('project-inspect')).toBeVisible();
    await page.getByTestId('bot-save').click();

    await expect(page).toHaveURL(/#\/bots\/bot_/);
    await expect(page.getByTestId('bot-header')).toContainText('Nova');
    await expect(page.getByTestId('bot-header')).toContainText('发布与测试助手');
    await expect(page.locator('.side-bot')).toHaveCount(4);

    // Edit
    await page.getByTestId('edit-bot-button').click();
    await page.getByTestId('bot-name-input').fill('Nova Studio');
    await page.getByTestId('bot-save').click();
    await expect(page.getByTestId('bot-header')).toContainText('Nova Studio');
    await expect(page.locator('.side-bot.active')).toContainText('Nova Studio');

    // Delete via menu + confirm dialog
    await page.getByTestId('bot-menu').click();
    await page.getByRole('menuitem', { name: '删除 Bot' }).click();
    await expect(page.locator('.confirm-dialog')).toContainText('删除 Nova Studio');
    await page.getByTestId('confirm-ok').click();
    await expect(page.locator('.side-bot')).toHaveCount(3, { timeout: 8_000 });
    await expect(page).toHaveURL(/#\/bots\/bot_/);
  });

  test('Settings: configure a model proxy, test ACP handshake, and tune general preferences', async ({ page }) => {
    await page.goto('/#/settings?tab=models');
    await expect(page.getByTestId('model-card')).toHaveCount(7);
    const modelList = page.locator('.model-list');
    await expect(modelList).toContainText('OpenCode');
    await expect(modelList).toContainText('Codex');
    await expect(modelList).toContainText('Claude Code');
    await expect(modelList).toContainText('Gemini CLI');
    await expect(modelList).toContainText('Kimi Code');
    await expect(modelList).toContainText('MiniMax Code');
    await expect(modelList).toContainText('反重力');
    await expect(modelList).not.toContainText('Hive Demo');
    await expect(modelList).not.toContainText('内置演示');

    // Existing model handshake test with the preview engine
    await page.getByTestId('model-test').first().click();
    await expect(page.getByTestId('model-test-result').first()).toContainText('连接正常', { timeout: 10_000 });
    await expect(page.getByTestId('model-test-result').first()).toContainText('协议 v1');

    // ACP quota (5-hour / weekly limits) for an agent exposing quota/status
    const codexCard = page.locator('[data-profile-id="profile_codex"]');
    await expect(codexCard).toContainText('5 小时 42%');
    await expect(codexCard).toContainText('周 68%');
    await codexCard.getByTestId('model-usage').click();
    const codexUsage = codexCard.getByTestId('model-usage-panel');
    await expect(codexUsage).toBeVisible();
    await expect(codexUsage).toContainText('5-hour limit');
    await expect(codexUsage).toContainText('Weekly limit');
    await expect(codexUsage).toContainText('42%');
    await expect(codexUsage).toContainText('68%');
    await expect(codexUsage).toContainText('近 5 小时');
    await expect(codexUsage).toContainText('近 7 天');

    // OpenCode, Kimi, MiniMax and Antigravity also expose online quota via their /usage APIs.
    const opencodeCard = page.locator('[data-profile-id="profile_opencode"]');
    await expect(opencodeCard).toContainText('周 60%');
    const opencodeConcurrency = opencodeCard.getByTestId('model-concurrency-input');
    await expect(opencodeConcurrency).toHaveValue('5');
    await opencodeCard.getByTestId('model-concurrency-up').click();
    await expect(opencodeConcurrency).toHaveValue('6');
    await opencodeCard.getByTestId('model-concurrency-down').click();
    await expect(opencodeConcurrency).toHaveValue('5');
    await expect(opencodeCard.getByTestId('model-edit')).toHaveCount(0);
    await opencodeCard.getByTestId('model-menu').click();
    await expect(page.getByRole('menuitem', { name: '编辑模型' })).toBeVisible();
    await page.keyboard.press('Escape');
    await opencodeCard.getByTestId('model-usage').click();
    const opencodeUsage = opencodeCard.getByTestId('model-usage-panel');
    await expect(opencodeUsage).toContainText('OpenCode Go');
    await expect(opencodeUsage).toContainText('5 小时限额');
    await expect(opencodeUsage).toContainText('本地会话 token 用量');
    const kimiCard = page.locator('[data-profile-id="profile_kimi"]');
    await kimiCard.getByTestId('model-usage').click();
    await expect(kimiCard.getByTestId('model-usage-panel')).toContainText('Kimi Code');
    await expect(kimiCard.getByTestId('model-usage-panel')).toContainText('周限额');

    // Add a model from a preset, with a per-model proxy and test it before saving
    await page.getByTestId('add-model').click();
    await expect(page.getByTestId('profile-modal')).toBeVisible();
    await expect(page.locator('.preset-row')).not.toContainText('Demo Agent');
    await page.getByTestId('preset-codex').click();
    await expect(page.getByTestId('profile-command-input')).toHaveValue('codex-acp');
    await expect(page.locator('#profile-args')).toHaveValue('');
    await page.getByTestId('preset-kimi').click();
    await expect(page.getByTestId('profile-command-input')).toHaveValue('kimi');
    await expect(page.locator('#profile-args')).toHaveValue('acp');
    await page.getByTestId('preset-minimax').click();
    await expect(page.getByTestId('profile-command-input')).toHaveValue('mcode');
    await expect(page.locator('#profile-args')).toHaveValue('acp');
    await page.getByTestId('preset-antigravity').click();
    await expect(page.getByTestId('profile-command-input')).toHaveValue('agy');
    await expect(page.locator('#profile-args')).toHaveValue('acp');
    await page.getByTestId('preset-opencode').click();
    await expect(page.getByTestId('profile-command-input')).toHaveValue('opencode');
    await page.getByTestId('profile-name-input').fill('OpenCode · 代理');
    await page.getByTestId('profile-proxy-input').fill('http://127.0.0.1:7890');
    await expect(page.getByTestId('profile-concurrency-input')).toHaveValue('5');
    await page.getByTestId('profile-concurrency-input').fill('3');
    await page.getByTestId('profile-test').click();
    await expect(page.getByTestId('profile-test-result')).toContainText('连接成功', { timeout: 10_000 });
    await page.getByTestId('profile-save').click();

    await expect(page.getByTestId('profile-modal')).toBeHidden();
    await expect(page.getByTestId('model-card')).toHaveCount(8);
    const newCard = page.getByTestId('model-card').last();
    await expect(newCard).toContainText('OpenCode · 代理');
    await expect(newCard).toContainText('代理 · 127.0.0.1:7890');
    await expect(newCard.getByTestId('model-concurrency-input')).toHaveValue('3');

    // Edit lives inside the card's dropdown menu; edit the proxy value there.
    await expect(newCard.getByTestId('model-edit')).toHaveCount(0);
    await newCard.getByTestId('model-menu').click();
    await page.getByRole('menuitem', { name: '编辑模型' }).click();
    await page.getByTestId('profile-proxy-input').fill('socks5://127.0.0.1:1080');
    await page.getByTestId('profile-save').click();
    await expect(page.getByTestId('model-card').last()).toContainText('代理 · 127.0.0.1:1080');
    await expect(newCard.getByTestId('model-concurrency-input')).toHaveValue('3');

    // General preferences: Enter only inserts newlines; mod+Enter is the explicit send shortcut.
    await page.getByTestId('settings-tab-general').click();
    await expect(page).toHaveURL(/tab=general/);
    await expect(page.locator('.shortcut-options')).toHaveCount(0);
    await expect(page.locator('.settings-tip')).toContainText('所有输入框按 Enter 只换行');
    await expect(page.locator('.settings-tip')).toContainText('Enter 可以快速发送消息或派发任务');

    await page.getByTestId('settings-tab-about').click();
    await expect(page.locator('.about-hero')).toContainText('Nookmoor');
    await expect(page.locator('.about-hero')).toContainText('Tauri 2');
    await expect(page.locator('.about-info-row').nth(1)).toContainText('数据存储位置');
  });

  test('Reset demo data restores the seeded workspace', async ({ page }) => {
    await page.goto('/#/settings?tab=about');
    await page.getByTestId('reset-demo').click();
    await expect(page.locator('.confirm-dialog')).toContainText('重置为演示数据');
    await page.getByTestId('confirm-ok').click();
    await expect(page).toHaveURL(/#\/bots\/bot_/);
    await expect(page.locator('.side-bot')).toHaveCount(3);
    await expect(page.getByTestId('bot-header')).toBeVisible();
  });
});
