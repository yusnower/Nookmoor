import { expect, open, test } from "nsh/test";
import { appRoot } from "./test-support";

test("loads seeded bots with isolated data", async () => {
  const app = await open(appRoot);
  await app.waitFor("Atlas");
  expect(app.texts()).toContain("Forge");
  expect(app.texts()).toContain("Muse");
  expect(app.texts()).toContain("Bots");
});

test("creates a bot through the native form", async () => {
  const app = await open(appRoot);
  await app.waitFor("Atlas");
  await app.press("New bot");
  await app.waitFor("Bot name");
  await app.press("Create bot");
  await app.waitFor("Enter a bot name");
  await app.type("text:e.g. Atlas", "Test Bot");
  await app.type(
    "text:~/Projects/my-project or an absolute path",
    new URL("../crates/core/fixtures", import.meta.url).pathname,
  );
  await app.press("Create bot");
  await app.waitFor("Test Bot");
});

test("commits IME text before creating a bot", async () => {
  const app = await open(appRoot);
  await app.waitFor("Atlas");
  await app.press("New bot");
  await app.waitFor("Bot name");
  await app.type("id:bot-name-input", "测试");
  await app.type(
    "text:~/Projects/my-project or an absolute path",
    new URL("../crates/core/fixtures", import.meta.url).pathname,
  );
  await app.compose("id:bot-name-input", "机器人");
  await app.press("Create bot");
  await app.waitFor("测试机器人");
});

test("switches language and appearance without leaving settings", async () => {
  const app = await open(appRoot, {
    platform: "macos",
    width: 1320,
    height: 860,
  });
  await app.waitFor("Atlas");
  await app.press("Settings");
  await app.press("Appearance");
  await app.waitFor("Follow system language");
  await app.press("Dark");
  await app.press("Language");
  await app.waitFor("简体中文");
  await app.press("简体中文");
  await app.waitFor("跟随系统语言");
  expect(app.texts()).toContain("设置");
  await app.press("浅色");
  await app.press("语言");
  await app.waitFor("English");
  await app.press("English");
  await app.waitFor("Follow system language");
});

test("keeps the main window alive after its close button", async () => {
  const app = await open(appRoot, {
    platform: "macos",
    width: 1320,
    height: 860,
  });
  await app.waitFor("Atlas");
  const window = app.window("main");
  await window.pressClose();
  expect(window.state()?.minimized).toBe(true);
  expect(window.state()?.visible).toBe(false);
});
