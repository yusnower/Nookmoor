import { expect, open, test } from "nsh/test";
import { appRoot, installAgent, useFixtureForForge } from "./test-support";

test("configures an offline agent and completes a real conversation", async () => {
  const app = await open(appRoot, { platform: "macos", width: 1320, height: 860 });
  await installAgent(app);
  await app.press("New conversation");
  await app.type("text:Ask a question or drop files here…", "hello");
  await app.press("Send");
  await app.waitUntil(
    () => app.texts().some((text) => text.includes("今天想一起处理什么")),
    { timeout: 15000 },
  );
  await app.waitUntil(() => app.enabled("ACP agents"), { timeout: 15000 });
  await app.press("ACP agents");
  await app.press("Nookmoor Demo 2.5 Pro");
  await app.waitUntil(() => app.texts().some((text) => text.includes("2.5 Pro")));
}, 45000);

test("dispatches a task, resumes its session and accepts the result", async () => {
  const app = await open(appRoot, { platform: "macos", width: 1320, height: 860 });
  await installAgent(app);
  await useFixtureForForge(app);
  await app.press("Task board");
  await app.type("text:Describe a task for Forge…", "修复一个简单问题");
  await app.press("Assign task");
  expect(app.value("id:task-input")).toBe("");
  await app.waitFor("修复一个简单问题", { timeout: 15000 });
  await app.waitFor("Complete", { timeout: 20000 });
  await app.press("修复一个简单问题");
  await app.waitFor("text:Continue with Forge…");
  await app.type("text:Continue with Forge…", "hello");
  await app.press("Send");
  expect(app.value("id:chat-input")).toBe("");
  await app.waitUntil(
    () => app.texts().some((text) => text.includes("今天想一起处理什么")),
    { timeout: 15000 },
  );
  await app.keyboard.press("escape");
  await app.waitFor("text:Continue with Forge…", { state: "gone" });
  await app.waitFor("Complete", { timeout: 20000 });
  await app.press("Complete");
  await app.waitFor("Completed");
}, 60000);

test("commits IME text and clears task inputs on send", async () => {
  const app = await open(appRoot, { platform: "macos", width: 1320, height: 860 });
  await installAgent(app);
  await useFixtureForForge(app);
  await app.press("Task board");
  const boardInput = "text:Describe a task for Forge…";
  await app.type(boardInput, "整理访谈");
  await app.compose("id:task-input", "记录");
  await app.press("Assign task");
  await app.waitUntil(() => app.value("id:task-input") === "", { timeout: 5000 });
  await app.waitFor("整理访谈记录", { timeout: 15000 });
  await app.waitFor("Complete", { timeout: 20000 });
  await app.press("整理访谈记录");
  await app.waitFor("text:Continue with Forge…");
  const drawerInput = "text:Continue with Forge…";
  await app.type(drawerInput, "补充");
  await app.compose("id:chat-input", "内容");
  await app.press("Send");
  await app.waitUntil(() => app.value("id:chat-input") === "", { timeout: 5000 });
  await app.waitFor("text:补充内容", { timeout: 10000 });
}, 60000);

test("commits IME text before selecting a model and clears search", async () => {
  const app = await open(appRoot, { platform: "macos", width: 1320, height: 860 });
  await installAgent(app);
  await app.press("New conversation");
  await app.waitFor("text:Ask a question or drop files here…");
  await app.press("ACP agents");
  await app.waitFor("id:model-picker-panel");
  await app.waitFor("id:model-picker-profile-quota-all", { timeout: 10000 });
  await app.waitFor("id:model-picker-search", { timeout: 10000 });
  await app.type("id:model-picker-search", "mini");
  await app.compose("id:model-picker-search", "x");
  await app.press("id:model-picker-profile >> nth=0");
  await app.waitUntil(() => app.value("id:model-picker-search") === "", { timeout: 5000 });
  await app.waitFor("id:model-picker-panel");
  await app.keyboard.press("escape");
  await app.waitFor("id:model-picker-panel", { state: "gone" });
}, 45000);

test("suggests bots and project files after @ in the composer", async () => {
  const app = await open(appRoot, { platform: "macos", width: 1320, height: 860 });
  await app.waitFor("Forge");
  const input = "text:Message Forge…";
  await app.type(input, "@Atl");
  await app.waitFor("id:mention-panel");
  await app.waitUntil(() => !app.texts().some((t) => t.includes("Searching project files")), { timeout: 10000 });
  await app.keyboard.press("enter");
  await app.waitFor("id:mention-panel", { state: "gone" });
  await app.wait(250);
  expect(app.value("id:chat-input")).toContain("@Atlas ");
  await app.clear("id:chat-input");

  await app.press("New bot");
  await app.waitFor("Bot name");
  await app.type("text:e.g. Atlas", "Mention Bot");
  await app.type(
    "text:~/Projects/my-project or an absolute path",
    new URL("../crates/core/fixtures", import.meta.url).pathname,
  );
  await app.press("Create bot");
  await app.waitFor("Mention Bot");
  await app.press("Mention Bot");
  await app.waitFor("text:Message Mention Bot…");
  const mentionInput = "text:Message Mention Bot…";
  await app.type(mentionInput, "@acp");
  await app.waitFor("id:mention-panel");
  await app.waitUntil(() => !app.texts().some((t) => t.includes("Searching project files")), { timeout: 10000 });
  await app.press("role:button[Open file: acp-demo-agent.mjs]");
  await app.waitFor("acp-demo-agent.mjs");
  await app.waitFor("id:mention-panel", { state: "gone" });
}, 45000);

test("suggests bots and project files from the task composer", async () => {
  const app = await open(appRoot, { platform: "macos", width: 1320, height: 860 });
  await app.waitFor("Forge");
  await app.press("Task board");
  await app.waitFor("text:Describe a task for Forge…");
  const input = "text:Describe a task for Forge…";
  await app.type(input, "@Atl");
  await app.waitFor("id:mention-panel");
  await app.waitUntil(() => !app.texts().some((t) => t.includes("Searching project files")), { timeout: 10000 });
  await app.keyboard.press("enter");
  await app.waitFor("id:mention-panel", { state: "gone" });
  await app.wait(250);
  expect(app.value("id:task-input")).toContain("@Atlas ");
}, 45000);

test("keeps a draft and previews pasted and dropped images", async () => {
  const app = await open(appRoot, { platform: "macos", width: 1320, height: 860 });
  await app.waitFor("Atlas");
  await app.press("对比 Tauri 2 与 Electron 的取舍");
  const input = "text:Continue the conversation…";
  const image = new URL("../assets/macos/icon.png", import.meta.url).pathname;
  await app.paste(input, { files: [image] });
  await app.waitUntil(() => app.texts().some((text) => /^image-.*\.png$/.test(text)));
  const pastedName = app.texts().find((text) => /^image-.*\.png$/.test(text));
  expect(pastedName).toBeDefined();
  await app.press(`Open file: ${pastedName}`);
  await app.waitUntil(() => app.texts().filter((text) => text === pastedName).length >= 2);
  await app.keyboard.press("escape");
  await app.waitFor("role:dialog", { state: "gone" });
  await app.dropFiles(input, [`file://${image}`]);
  await app.waitFor("icon.png");
  await app.press("Open file: icon.png");
  await app.waitFor("Open with system app");
  await app.keyboard.press("escape");
  await app.waitFor("role:dialog", { state: "gone" });
  await app.type(input, "");
  await app.compose(input, "ni hao");
  await app.compose(input, "");
  await app.type(input, "保留这段草稿");
  await app.press("Settings");
  await app.press("Appearance");
  await app.press("Language");
  await app.waitFor("简体中文");
  await app.press("简体中文");
  await app.waitFor("跟随系统语言");
  await app.press("语言");
  await app.waitFor("English");
  await app.press("English");
  await app.press("对比 Tauri 2 与 Electron 的取舍");
  expect(app.value("保留这段草稿")).toBe("保留这段草稿");
  expect(app.texts().some((text) => text === "icon.png" || /^image-.*\.png$/.test(text))).toBe(true);
}, 45000);

test("switches the task board model from the composer", async () => {
  const app = await open(appRoot, { platform: "macos", width: 1320, height: 860 });
  await installAgent(app);
  await useFixtureForForge(app);
  await app.press("Task board");
  await app.waitFor("id:task-model-trigger");
  await app.waitFor("id:task-model-quota-bar", { timeout: 10000 });
  expect(app.layout("id:composer-quota")).toBeNull();
  const taskTrigger = app.layout("id:task-model-trigger");
  const taskQuotaBar = app.layout("id:task-model-quota-bar");
  if (!taskTrigger || !taskQuotaBar) {
    throw new Error("Task composer model quota bar must be measurable inside its trigger");
  }
  expect(taskQuotaBar.x).toBeGreaterThanOrEqual(taskTrigger.x);
  expect(taskQuotaBar.x + taskQuotaBar.width).toBeLessThanOrEqual(taskTrigger.x + taskTrigger.width + 1);
  expect(taskQuotaBar.y).toBeGreaterThanOrEqual(taskTrigger.y + taskTrigger.height / 2);
  expect(taskQuotaBar.y + taskQuotaBar.height).toBeLessThanOrEqual(taskTrigger.y + taskTrigger.height + 1);
  await app.press("id:task-model-quota");
  await app.waitFor("id:task-quota-panel");
  await app.waitFor("id:model-picker-panel", { state: "gone" });
  await app.waitUntil(() => app.texts().some((text) => text.includes("Fixture agent")));
  await app.keyboard.press("escape");
  await app.waitFor("id:task-quota-panel", { state: "gone" });
  await app.press("id:task-model-trigger");
  await app.waitFor("id:model-picker-panel");
  await app.press("Nookmoor Demo 2.5 Pro");
  await app.waitFor("id:model-picker-panel");
  await app.keyboard.press("escape");
  await app.waitFor("id:model-picker-panel", { state: "gone" });
  await app.waitUntil(() => app.texts().some((text) => text.includes("2.5 Pro")));
  await app.press("Chat");
  await app.waitFor("text:Message Forge…");
  await app.press("Task board");
  await app.waitFor("id:task-model-trigger");
}, 45000);

test("filters models, uses the effort slider and toggles fast mode", async () => {
  const app = await open(appRoot, { platform: "macos", width: 1320, height: 860 });
  await installAgent(app);
  await app.press("New conversation");
  await app.waitFor("text:Ask a question or drop files here…");
  await app.press("ACP agents");
  await app.waitFor("id:model-picker-panel");
  await app.waitFor("id:model-picker-profile-quota-all", { timeout: 10000 });
  const expandedQuota = app.texts("id:model-picker-profile-quota-all").join(" ");
  expect(expandedQuota).toContain("5h");
  expect(expandedQuota).toContain("Week");
  expect(expandedQuota).toContain("58% left");
  expect(expandedQuota).toContain("32% left");
  await app.waitFor("Fast mode");
  await app.press("id:model-picker-fast-toggle");
  await app.type("id:model-picker-search", "mini");
  await app.waitUntil(
    () =>
      app.texts().some((text) => text.includes("Nookmoor Demo Mini")) &&
      !app.texts().some((text) => text.includes("Nookmoor Demo 2.5 Pro")),
  );
  await app.press("Nookmoor Demo Mini");
  await app.waitFor("id:model-picker-panel");
  await app.waitFor("id:model-fast-indicator");
  await app.keyboard.press("escape");
  await app.waitFor("id:model-picker-panel", { state: "gone" });
  await app.waitFor("id:model-fast-indicator");
  await app.waitUntil(() => app.texts().some((text) => text.includes("Demo Mini")));

  await app.press("ACP agents");
  await app.waitFor("id:model-picker-panel");
  await app.waitFor("Fast mode");
  expect(app.value("id:model-picker-search")).toBe("");
  await app.press("role:button[高]");
  await app.waitFor("id:model-picker-panel");
  await app.keyboard.press("escape");
  await app.waitFor("id:model-picker-panel", { state: "gone" });
  await app.waitFor("id:model-fast-indicator");
  await app.waitUntil(() => app.texts().some((text) => text === "高"));
}, 45000);

test("opens the current model quota details from the composer usage link", async () => {
  const app = await open(appRoot, { platform: "macos", width: 1320, height: 860 });
  await installAgent(app);
  await app.press("New conversation");
  await app.waitFor("text:Ask a question or drop files here…");
  await app.waitFor("id:chat-model-quota-bar", { timeout: 10000 });
  await app.press("id:chat-model-quota");
  await app.waitFor("id:chat-quota-panel");
  await app.waitFor("id:model-picker-panel", { state: "gone" });
  await app.waitUntil(() => app.texts().some((text) => text.includes("Fixture agent")));
  await app.keyboard.press("escape");
  await app.waitFor("id:chat-quota-panel", { state: "gone" });
}, 45000);
test("keeps long-thread composition smooth through Markdown lists and IME", async () => {
  const app = await open(appRoot, { platform: "macos", width: 1320, height: 860 });
  await installAgent(app);
  await app.press("New conversation");
  await app.waitFor("text:Ask a question or drop files here…");
  const longPrompt = Array.from({ length: 48 }, (_, index) => `第 ${index + 1} 行背景资料，用来形成超过一屏的聊天记录。`).join("\n");
  await app.paste("text:Ask a question or drop files here…", { text: longPrompt });
  await app.waitUntil(() => (app.value("id:chat-input")?.length ?? 0) > 1000);
  await app.press("id:chat-send");
  await app.waitUntil(
    () => app.texts().some((text) => text.includes("先定义清楚目标")),
    { timeout: 20000 },
  );
  await app.type("id:chat-input", "- 列表项");
  await app.keyboard.press("shift+enter");
  await app.wait(150);
  expect(app.value("id:chat-input")).toBe("- 列表项\n- ");
  await app.type("id:chat-input", "第二项");
  await app.keyboard.press("shift+enter");
  await app.wait(150);
  expect(app.value("id:chat-input")).toBe("- 列表项\n- 第二项\n- ");

  // Composing on the last line must keep the input value and its visible
  // layout while the candidate panel is positioned from the native caret.
  const beforeCompose = app.layout("id:chat-input");
  await app.compose("id:chat-input", "ni hao");
  await app.wait(100);
  expect(app.value("id:chat-input")).toBe("- 列表项\n- 第二项\n- ");
  const duringCompose = app.layout("id:chat-input");
  if (!beforeCompose || !duringCompose) {
    throw new Error("Composer input must stay measurable while composing on the last line");
  }
  expect(duringCompose.clipped).toBe(false);
  expect(duringCompose.y).toBeGreaterThanOrEqual(0);
  expect(duringCompose.y + duringCompose.height).toBeLessThanOrEqual(860);
  await app.compose("id:chat-input", "");
  await app.type("id:chat-input", "继续");
  expect(app.value("id:chat-input")).toBe("- 列表项\n- 第二项\n- 继续");
  expect(app.layout("id:chat-jump-bottom")).toBeNull();
}, 60000);
