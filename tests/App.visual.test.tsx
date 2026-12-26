import { App, expect, open, test } from "nsh/test";
import { appRoot, installAgent, useFixtureForForge } from "./test-support";

async function capture(app: App, path: string) {
  try {
    await app.screenshot(path);
  } catch (error) {
    if (!String(error).includes("a screenshot needs a real platform")) {
      throw error;
    }
  }
}

test("bots on macOS light", async () => {
  const app = await open(appRoot, {
    platform: "macos",
    width: 1320,
    height: 860,
    colorScheme: "light",
  });
  await app.waitFor("Forge");
  expect(app.texts()).toContain("Atlas");
  expect(app.texts()).toContain("Muse");
  expect(app.texts().some((text) => text.startsWith("Discuss this project with Forge"))).toBe(true);
  expect(app.texts().some((text) => text.includes("{name}"))).toBe(false);
  await capture(app, "/tmp/nookmoor-nsh-shots/bots-light.png");
  await app.press("New bot");
  await app.waitFor("Create bot");
  await capture(app, "/tmp/nookmoor-nsh-shots/bot-form-light.png");
});

test("bots on macOS dark", async () => {
  const app = await open(appRoot, {
    platform: "macos",
    width: 1320,
    height: 860,
    colorScheme: "dark",
  });
  await app.waitFor("Forge");
  await capture(app, "/tmp/nookmoor-nsh-shots/bots-dark.png");
});

test("sidebar quota popover on macOS light", async () => {
  const app = await open(appRoot, {
    platform: "macos",
    width: 1320,
    height: 860,
    colorScheme: "light",
  });
  await app.waitFor("Forge");
  await app.press("Quota");
  await app.waitFor("No quota data");
  await capture(app, "/tmp/nookmoor-nsh-shots/sidebar-quota-light.png");
  await app.keyboard.press("escape");
  await app.waitFor("No quota data", { state: "gone" });
});

test("short user message keeps a readable bubble on macOS", async () => {
  const app = await open(appRoot, {
    platform: "macos",
    width: 1320,
    height: 860,
    colorScheme: "light",
  });
  await installAgent(app);
  await app.press("New conversation");
  await app.type("text:Ask a question or drop files here…", "123");
  await app.press("Send");
  await app.waitUntil(
    () => app.texts().some((text) => text.includes("今天想一起处理什么")),
    { timeout: 15000 },
  );
  const bubble = app.layout("id:user-message-bubble");
  if (!bubble) throw new Error("User message bubble must be measurable");
  expect(bubble.width).toBeGreaterThan(45);
  expect(bubble.height).toBeLessThan(60);
  await capture(app, "/tmp/nookmoor-nsh-shots/conversation-short-light.png");
});

test("long model labels stay inside the composer on macOS", async () => {
  const app = await open(appRoot, {
    platform: "macos",
    width: 1320,
    height: 860,
    colorScheme: "light",
  });
  await installAgent(app, [["NOOKMOOR_DEMO_MODEL_LABEL", "OpenCode Go / DeepSeek V4.1 Flash 1214"]]);
  await useFixtureForForge(app);
  await app.waitUntil(
    () => app.texts().some((text) => text.includes("OpenCode Go / DeepSeek V4.1 Flash 1214")),
  );
  await app.setViewport(1040, 700);
  await app.waitFor("id:chat-model-quota-bar", { timeout: 10000 });
  const trigger = app.layout("id:chat-model-trigger");
  const label = app.layout("id:chat-model-label");
  const weight = app.layout("id:chat-model-weight");
  const quota = app.layout("id:chat-model-quota");
  const bar = app.layout("id:chat-model-quota-bar");
  const send = app.layout("id:chat-send");
  if (!trigger || !label || !weight || !send || !bar) {
    throw new Error("Composer controls must have measurable bounds");
  }
  expect(trigger.width).toBeLessThanOrEqual(340);
  expect(label.width).toBeGreaterThan(0);
  expect(weight.width).toBeGreaterThan(0);
  expect(weight.clipped).toBe(false);
  expect(label.x + label.width).toBeLessThanOrEqual(weight.x + 1);
  expect(weight.x - (label.x + label.width)).toBeLessThanOrEqual(2);
  expect(weight.x + weight.width).toBeLessThanOrEqual(trigger.x + trigger.width);
  if (quota) {
    expect(quota.x).toBeGreaterThanOrEqual(trigger.x);
    expect(quota.x + quota.width).toBeLessThanOrEqual(trigger.x + trigger.width + 1);
    expect(quota.y).toBeGreaterThanOrEqual(trigger.y);
    expect(quota.y + quota.height).toBeLessThanOrEqual(trigger.y + trigger.height + 1);
    expect(quota.clipped).toBe(false);
  }
  expect(bar.x).toBeGreaterThanOrEqual(trigger.x);
  expect(bar.x + bar.width).toBeLessThanOrEqual(trigger.x + trigger.width + 1);
  expect(bar.width).toBeGreaterThanOrEqual(trigger.width - 20);
  expect(bar.y).toBeGreaterThanOrEqual(trigger.y + trigger.height / 2);
  expect(bar.y + bar.height).toBeLessThanOrEqual(trigger.y + trigger.height + 1);
  expect(bar.height).toBeLessThanOrEqual(4);
  expect(send.x).toBeGreaterThanOrEqual(trigger.x + trigger.width);
  expect(send.clipped).toBe(false);
  expect(Math.abs(trigger.height - send.height)).toBeLessThanOrEqual(1);
  await capture(app, "/tmp/nookmoor-nsh-shots/composer-long-model-min-light.png");
});

test("conversation history and composer on macOS", async () => {
  const app = await open(appRoot, {
    platform: "macos",
    width: 1320,
    height: 860,
    colorScheme: "light",
  });
  await app.waitFor("Atlas");
  await app.press("对比 Tauri 2 与 Electron 的取舍");
  await app.waitFor("text:Continue the conversation…");
  await capture(app, "/tmp/nookmoor-nsh-shots/conversation-light.png");
});

test("task board and complete chat drawer on macOS", async () => {
  const app = await open(appRoot, {
    platform: "macos",
    width: 1320,
    height: 860,
    colorScheme: "light",
  });
  await app.waitFor("Forge");
  await app.press("Forge");
  await app.press("Task board");
  await app.press("Completed");
  await app.waitFor("重构首页 Hero 区域的响应式布局");
  await capture(app, "/tmp/nookmoor-nsh-shots/tasks-light.png");
  await app.press("重构首页 Hero 区域的响应式布局");
  await app.waitFor("text:Continue with Forge…");
  await capture(app, "/tmp/nookmoor-nsh-shots/task-drawer-light.png");
});

test("bot chat shows only final results and opens a task reference", async () => {
  const app = await open(appRoot, {
    platform: "macos",
    width: 1320,
    height: 860,
    colorScheme: "light",
  });
  await app.waitFor("Forge");
  await app.press("Atlas");
  await app.waitFor("访谈验证任务");
  await capture(app, "/tmp/nookmoor-nsh-shots/bot-chat-task-link-light.png");
  expect(app.texts().some((text) => text.includes("读取访谈摘要与机会清单"))).toBe(false);
  await app.press("View details");
  await app.waitFor("text:Continue with Atlas…");
  await capture(app, "/tmp/nookmoor-nsh-shots/bot-chat-task-drawer-light.png");
});

test("settings models and appearance on macOS dark", async () => {
  const app = await open(appRoot, {
    platform: "macos",
    width: 1320,
    height: 860,
    colorScheme: "dark",
    reducedMotion: true,
  });
  await app.waitFor("Forge");
  await app.press("Settings");
  await app.waitFor("Models & agents");
  await capture(app, "/tmp/nookmoor-nsh-shots/settings-models-dark.png");
  await app.press("Appearance");
  await app.waitFor("Follow system language");
  await capture(app, "/tmp/nookmoor-nsh-shots/settings-appearance-dark.png");
  await app.setViewport(1040, 700);
  await capture(app, "/tmp/nookmoor-nsh-shots/settings-appearance-min-dark.png");
});

test("settings light tabs, chat landing and model picker on macOS", async () => {
  const app = await open(appRoot, {
    platform: "macos",
    width: 1320,
    height: 860,
    colorScheme: "light",
  });
  await app.waitFor("Forge");
  await app.press("Settings");
  await app.waitFor("Configured models");
  await capture(app, "/tmp/nookmoor-nsh-shots/settings-models-light.png");
  await app.press("MCP & Skills");
  await app.waitFor(
    "Collaborate, create tasks, and manage project work through chat",
  );
  await capture(app, "/tmp/nookmoor-nsh-shots/settings-tools-light.png");
  await app.press("General");
  await app.waitFor("Defaults");
  await capture(app, "/tmp/nookmoor-nsh-shots/settings-general-light.png");
  await app.press("About");
  await app.waitFor("Data location");
  await capture(app, "/tmp/nookmoor-nsh-shots/settings-about-light.png");
  await app.press("New conversation");
  await app.waitFor("How can I help?");
  await capture(app, "/tmp/nookmoor-nsh-shots/chat-landing-light.png");
  await app.press("ACP agents");
  await app.wait(350);
  await capture(app, "/tmp/nookmoor-nsh-shots/model-picker-light.png");
  await app.keyboard.press("escape");
  await app.wait(150);
});

test("bot chat pending states, tags, mention tokens and info on macOS light", async () => {
  const app = await open(appRoot, {
    platform: "macos",
    width: 1320,
    height: 860,
    colorScheme: "light",
  });
  await installAgent(app, [["NOOKMOOR_DEMO_STEP_DELAY_MS", "1400"]]);
  await useFixtureForForge(app);
  await app.press("More bot actions");
  await app.waitFor("id:bot-actions-menu");
  await capture(app, "/tmp/nookmoor-nsh-shots/bot-actions-menu-light.png");
  await app.press("Edit bot");
  await app.waitFor("text:Default model");
  await app.type("text:e.g. frontend, research", "design, research");
  await app.press("Save changes");
  await app.waitFor("Save changes", { state: "gone" });
  await app.waitFor("#design");
  await capture(app, "/tmp/nookmoor-nsh-shots/bot-header-tags-light.png");
  await app.press("Chat");
  const input = "text:Message Forge…";
  await app.waitFor(input);
  await app.type(input, "@Atl");
  await app.waitFor("id:mention-panel");
  await app.keyboard.press("enter");
  await app.waitFor("id:composer-mention-token");
  await capture(app, "/tmp/nookmoor-nsh-shots/composer-mention-token-light.png");
  await app.type("id:chat-input", "hello");
  await app.press("Send");
  await app.waitFor("id:message-thinking-badge");
  await app.waitFor("id:bot-pending-placeholder");
  await capture(app, "/tmp/nookmoor-nsh-shots/bot-pending-light.png");
  await app.waitFor("id:assistant-reply-quote", { timeout: 25000 });
  await capture(app, "/tmp/nookmoor-nsh-shots/bot-reply-quote-light.png");
  await app.press("text:@Atlas");
  await app.waitFor("id:mention-info-panel");
  await capture(app, "/tmp/nookmoor-nsh-shots/mention-info-light.png");
}, 60000);

test("task menu and colored tag filter on macOS light", async () => {
  const app = await open(appRoot, {
    platform: "macos",
    width: 1320,
    height: 860,
    colorScheme: "light",
  });
  await app.waitFor("Forge");
  await app.press("Forge");
  await app.press("Task board");
  await app.press("Completed");
  await app.waitFor("重构首页 Hero 区域的响应式布局");
  await app.press("Task actions");
  await app.waitFor("id:task-menu-panel");
  await capture(app, "/tmp/nookmoor-nsh-shots/task-menu-light.png");
  await app.keyboard.press("escape");
  await app.waitFor("id:task-menu-panel", { state: "gone" });
  await app.press("Filter by tags");
  await app.waitFor("id:tag-filter-panel");
  await app.waitFor("id:tag-filter-label >> text:项目");
  await capture(app, "/tmp/nookmoor-nsh-shots/tag-filter-labels-light.png");
  await app.press("id:tag-filter-label >> text:项目");
  await app.waitFor("id:tag-filter-value");
  await capture(app, "/tmp/nookmoor-nsh-shots/tag-filter-values-light.png");
  await app.keyboard.press("escape");
  await app.waitFor("id:tag-filter-panel", { state: "gone" });
}, 45000);
test("model picker expands all quotas for the selected agent on macOS light", async () => {
  const app = await open(appRoot, {
    platform: "macos",
    width: 1320,
    height: 860,
    colorScheme: "light",
  });
  await installAgent(app);
  await app.press("New conversation");
  await app.waitFor("text:Ask a question or drop files here…");
  await app.press("ACP agents");
  await app.waitFor("id:model-picker-profile-quota-all", { timeout: 10000 });
  const all = app.texts("id:model-picker-profile-quota-all").join(" ");
  expect(all).toContain("5h");
  expect(all).toContain("Week");
  await capture(app, "/tmp/nookmoor-nsh-shots/model-picker-expanded-light.png");
  await app.press("Claude Code");
  await app.waitFor("id:model-picker-profile-quota-all", { state: "gone" });
  await app.press("Fixture agent");
  await app.waitFor("id:model-picker-profile-quota-all", { timeout: 5000 });
  await app.keyboard.press("escape");
  await app.waitFor("id:model-picker-panel", { state: "gone" });
}, 45000);
