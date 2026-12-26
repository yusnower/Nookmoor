import { expect, open, test } from "nsh/test";
import { appRoot, agent, installAgent } from "./test-support";

test("edits, copies and deletes a model profile", async () => {
  const app = await open(appRoot, { platform: "macos", width: 1320, height: 860 });
  await installAgent(app);
  await app.press("Fixture agent · More model actions");
  await app.press("Edit model");
  await app.waitFor("Command");
  await app.press("Test connection");
  await app.waitUntil(
    () => app.texts().some((text) => text.includes("Nookmoor Demo Agent")),
    { timeout: 15000 },
  );
  await app.type("text:Fixture agent", " edited");
  await app.waitUntil(() => !app.texts().some((text) => text.includes("Connected ·")));
  await app.press("role:dialog >> Save changes");
  await app.waitFor("Save changes", { state: "gone" });
  await app.waitFor("Fixture agent edited");
  await app.press("Fixture agent edited · More model actions");
  await app.press("Copy command");
  expect(app.clipboard()).toBe(`node ${agent}`);
  await app.waitFor("Command copied");
  const noticeCount = app.count("id:notice");
  expect(noticeCount).toBeGreaterThan(1);
  const notices = Array.from({ length: noticeCount }, (_, index) =>
    app.layout(`id:notice >> nth=${index}`),
  ).filter((layout) => layout !== null);
  expect(notices.length).toBe(noticeCount);
  const front = notices.reduce((best, item) => (item.width > best.width ? item : best));
  const behind = notices
    .filter((item) => item !== front)
    .sort((left, right) => left.y - right.y)[0];
  expect(front.y).toBeLessThanOrEqual(24);
  expect(Math.abs(front.x + front.width / 2 - 660)).toBeLessThanOrEqual(2);
  expect(behind.y).toBeGreaterThan(front.y);
  expect(behind.y - front.y).toBeLessThanOrEqual(10);
  expect(behind.width).toBeLessThan(front.width);
  await app.press("Fixture agent edited · More model actions");
  await app.press("Delete model");
  await app.waitFor("Delete “Fixture agent edited”?");
  await app.press("role:dialog >> Delete model");
  await app.waitFor("Fixture agent edited", { state: "gone" });
}, 45000);

test("aligns settings dropdown menus with their triggers", async () => {
  const app = await open(appRoot, { platform: "macos", width: 1320, height: 860 });
  await app.waitFor("Forge");
  await app.press("Settings");
  await app.waitFor("Configured models");
  await app.press("General");
  await app.waitFor("Defaults");
  await app.press("settings-default-model-trigger");
  await app.waitFor("id:select-menu");
  const generalTrigger = app.layout("id:settings-default-model-trigger");
  const generalMenu = app.layout("id:select-menu");
  if (!generalTrigger || !generalMenu) {
    throw new Error("general dropdown bounds must be measurable");
  }
  expect(Math.abs(generalMenu.x - generalTrigger.x)).toBeLessThanOrEqual(1);
  expect(
    Math.abs(generalMenu.x + generalMenu.width - (generalTrigger.x + generalTrigger.width)),
  ).toBeLessThanOrEqual(1);
  await app.keyboard.press("escape");
  await app.waitFor("id:select-menu", { state: "gone" });

  await app.press("Appearance");
  await app.waitFor("Follow system language");
  await app.press("settings-language-trigger");
  await app.waitFor("id:select-menu");
  const languageTrigger = app.layout("id:settings-language-trigger");
  const languageMenu = app.layout("id:select-menu");
  if (!languageTrigger || !languageMenu) {
    throw new Error("language dropdown bounds must be measurable");
  }
  expect(Math.abs(languageMenu.x - languageTrigger.x)).toBeLessThanOrEqual(1);
  expect(
    Math.abs(languageMenu.x + languageMenu.width - (languageTrigger.x + languageTrigger.width)),
  ).toBeLessThanOrEqual(1);
}, 45000);

test("anchors the model actions menu under its trigger", async () => {
  const app = await open(appRoot, { platform: "macos", width: 1320, height: 860 });
  await app.waitFor("Forge");
  await app.press("Settings");
  await app.waitFor("Configured models");
  const trigger = app.layout("label:OpenCode · More model actions");
  if (!trigger) throw new Error("model actions trigger must be measurable");
  await app.press("OpenCode · More model actions");
  await app.waitFor("id:settings-model-menu");
  await app.wait(200);
  const menu = app.layout("id:settings-model-menu");
  if (!menu) throw new Error("model actions menu must be measurable");
  expect(Math.abs(menu.x + menu.width - (trigger.x + trigger.width))).toBeLessThanOrEqual(8);
  expect(menu.y).toBeGreaterThanOrEqual(trigger.y + trigger.height);
  await app.press("text:Copy command");
  await app.waitFor("id:settings-model-menu", { state: "gone" });
}, 45000);
