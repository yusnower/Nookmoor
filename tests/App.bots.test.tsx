import { expect, open, test } from "nsh/test";
import { appRoot, installAgent, useFixtureForForge } from "./test-support";

test("creates and deletes a bot with a guarded empty-history action", async () => {
  const app = await open(appRoot, { platform: "macos", width: 1320, height: 860 });
  await app.waitFor("Atlas");
  await app.press("New bot");
  await app.type("text:e.g. Atlas", "Test Bot");
  await app.type(
    "text:~/Projects/my-project or an absolute path",
    new URL("../crates/core/fixtures", import.meta.url).pathname,
  );
  await app.press("Create bot");
  await app.waitFor("Test Bot");
  await app.press("Test Bot");
  await app.press("More bot actions");
  await app.waitFor("id:bot-actions-menu");
  const menuTexts = app.texts("id:bot-actions-menu");
  expect(menuTexts.some((item) => item.includes("Open project folder"))).toBe(true);
  expect(menuTexts.some((item) => item.includes("Edit bot"))).toBe(true);
  expect(app.enabled("Clear chat history") ?? true).toBe(false);
  await app.press("Delete bot");
  await app.waitFor("Delete Test Bot?");
  await app.keyboard.press("escape");
  await app.waitFor("Delete Test Bot?", { state: "gone" });
  await app.press("More bot actions");
  await app.waitFor("id:bot-actions-menu");
  await app.press("Delete bot");
  await app.waitFor("Delete Test Bot?");
  await app.press("role:dialog >> Delete bot");
  await app.waitFor("Test Bot", { state: "gone" });
}, 45000);

test("sends a bot chat and clears only its history", async () => {
  const app = await open(appRoot, { platform: "macos", width: 1320, height: 860 });
  await installAgent(app);
  await useFixtureForForge(app);
  await app.type("text:Message Forge…", "hello");
  await app.press("Send");
  await app.waitUntil(
    () => app.texts().some((text) => text.includes("我以本地项目")),
    { timeout: 15000 },
  );
  await app.waitUntil(() => app.enabled("ACP agents"), { timeout: 15000 });
  await app.press("More bot actions");
  await app.waitFor("id:bot-actions-menu");
  await app.press("Clear chat history");
  await app.waitFor("Clear chat with Forge?");
  await app.press("role:dialog >> Clear chat");
  await app.waitFor("text:Discuss this project with Forge");
  expect(app.texts().some((text) => text.includes("我以本地项目"))).toBe(false);
  await app.press("Task board");
  await app.waitFor("Unfinished");
}, 45000);

test("adds bot tags, retargets composer mentions and shows sent mention info", async () => {
  const app = await open(appRoot, { platform: "macos", width: 1320, height: 860 });
  await installAgent(app);
  await useFixtureForForge(app);
  await app.press("More bot actions");
  await app.waitFor("id:bot-actions-menu");
  await app.press("Edit bot");
  await app.waitFor("text:Default model");
  await app.type("text:e.g. frontend, research", "design, research");
  await app.press("Save changes");
  await app.waitFor("Save changes", { state: "gone" });
  await app.waitFor("#design");
  await app.waitFor("#research");
  await app.press("Chat");
  const input = "text:Message Forge…";
  await app.waitFor(input);
  await app.type(input, "@Atl");
  await app.waitFor("id:mention-panel");
  await app.keyboard.press("enter");
  await app.waitFor("id:composer-mention-token");
  expect(app.value("id:chat-input")).toContain("@Atlas");
  await app.press("id:composer-mention-token");
  await app.waitFor("id:mention-panel");
  await app.press("Muse");
  await app.waitFor("id:mention-panel", { state: "gone" });
  await app.waitUntil(() => (app.value("id:chat-input")?.includes("@Muse") ?? false), { timeout: 5000 });
  expect(app.value("id:chat-input")).not.toContain("@Atlas");
  await app.type("id:chat-input", "hello");
  await app.press("Send");
  await app.waitFor("text:@Muse", { timeout: 15000 });
  await app.waitFor("id:assistant-reply-quote", { timeout: 20000 });
  expect(app.texts().some((text) => text.includes("#design"))).toBe(true);
  expect(app.texts().some((text) => text.includes("#research"))).toBe(true);
  await app.press("text:@Muse");
  await app.waitFor("id:mention-info-panel");
  const info = app.texts("id:mention-info-panel").join("\n");
  expect(info).toContain("Muse");
  expect(info).toContain("bot_muse");
  expect(info).toContain("内容策略与品牌表达");
  await app.press("Task board");
  await app.waitFor("id:mention-info-panel", { state: "gone" });
}, 45000);

test("keeps queued bot questions independently pending with reply quotes", async () => {
  const app = await open(appRoot, { platform: "macos", width: 1320, height: 860 });
  await installAgent(app, [["NOOKMOOR_DEMO_STEP_DELAY_MS", "1400"]]);
  await useFixtureForForge(app);
  await app.press("Chat");
  const input = "text:Message Forge…";
  await app.waitFor(input);
  await app.type(input, "第一个问题 alpha");
  await app.press("Send");
  await app.waitFor("id:message-thinking-badge");
  await app.waitFor("id:bot-pending-placeholder");
  await app.type(input, "第二个问题 beta");
  await app.press("id:chat-send");
  await app.waitUntil(() => app.count("id:bot-pending-item") === 2, { timeout: 5000 });
  await app.waitFor("Thinking about 2 questions");
  await app.waitUntil(() => app.count("id:assistant-reply-quote") === 2, {
    timeout: 30000,
  });
  await app.waitFor("id:bot-pending-placeholder", { state: "gone" });
  expect(app.count("id:message-thinking-badge")).toBe(0);
  const quotes = app.texts("id:assistant-reply-quote").join("\n");
  expect(quotes).toContain("第一个问题 alpha");
  expect(quotes).toContain("第二个问题 beta");
}, 60000);
