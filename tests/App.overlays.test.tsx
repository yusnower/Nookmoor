import { expect, open, test } from "nsh/test";
import { appRoot, installAgent, useFixtureForForge } from "./test-support";

test("cancels an active task after a real confirmation", async () => {
  const app = await open(appRoot, { platform: "macos", width: 1320, height: 860 });
  await installAgent(app, [["NOOKMOOR_DEMO_STEP_DELAY_MS", "6000"]]);
  await useFixtureForForge(app);
  await app.press("Task board");
  await app.type("text:Describe a task for Forge…", "修复一个需要取消的问题");
  await app.press("Assign task");
  await app.waitFor("修复一个需要取消的问题");
  await app.waitUntil(() => app.shows("Queued") || app.shows("Running"));
  if (app.shows("Queued")) {
    await app.press("Queued");
  } else {
    await app.press("Running");
  }
  await app.waitFor("Stop this task?");
  await app.press("role:dialog >> Stop task");
  await app.waitFor("Stop this task?", { state: "gone" });
  await app.press("修复一个需要取消的问题");
  await app.waitFor("Cancelled", { timeout: 20000 });
}, 60000);

test("auto-approves a permission in a normal conversation", async () => {
  const app = await open(appRoot, { platform: "macos", width: 1320, height: 860 });
  await installAgent(app);
  await app.press("New conversation");
  await app.type("text:Ask a question or drop files here…", "修改 src/main.rs 修复问题");
  await app.press("Send");
  await app.waitUntil(
    () => app.texts().some((text) => text.includes("已完成任务")),
    { timeout: 20000 },
  );
  expect(app.shows("Allow once")).toBe(false);
  expect(app.shows("Approval required")).toBe(false);
  await app.waitUntil(() => app.enabled("ACP agents"), { timeout: 20000 });
}, 45000);

test("closes the tag editor when pressing outside the centered dialog", async () => {
  const app = await open(appRoot, { platform: "macos", width: 1320, height: 860 });
  await app.waitFor("Atlas");
  await app.press("Forge");
  await app.press("Task board");
  await app.press("Completed");
  await app.waitFor("重构首页 Hero 区域的响应式布局");
  await app.press("Task actions");
  await app.waitFor("id:task-menu-panel");
  await app.press("Edit tags");
  await app.waitFor("Save tags");
  const scrim = app.layout("id:modal-scrim");
  if (!scrim) throw new Error("tag editor scrim must be measurable");
  await app.press("id:modal-scrim", { position: { x: 20, y: 20 } });
  await app.waitFor("Save tags", { state: "gone" });
}, 45000);

test("commits IME text before saving task tags", async () => {
  const app = await open(appRoot, { platform: "macos", width: 1320, height: 860 });
  await app.waitFor("Atlas");
  await app.press("Forge");
  await app.press("Task board");
  await app.press("Completed");
  await app.waitFor("重构首页 Hero 区域的响应式布局");
  await app.press("Task actions");
  await app.waitFor("id:task-menu-panel");
  await app.press("Edit tags");
  await app.waitFor("Save tags");
  await app.press("role:dialog >> Add tag");
  await app.type("label:Label 3", "发布");
  await app.type("label:Value 3", "待办");
  await app.compose("label:Label 3", "状态");
  await app.press("Save tags");
  await app.waitFor("Save tags", { state: "gone" });
  await app.waitFor("发布状态");
}, 45000);

test("closes tag dialogs and confirmations from the top layer", async () => {
  const app = await open(appRoot, { platform: "macos", width: 1320, height: 860 });
  await app.waitFor("Atlas");
  await app.press("Forge");
  await app.press("Task board");
  await app.press("Completed");
  await app.waitFor("重构首页 Hero 区域的响应式布局");
  await app.press("Task actions");
  await app.waitFor("id:task-menu-panel");
  await app.press("Edit tags");
  await app.waitFor("Save tags");
  await app.press("role:dialog >> Add tag");
  await app.type("label:Label 3", "阶段");
  await app.type("label:Value 3", "QA");
  await app.press("Save tags");
  await app.waitFor("Save tags", { state: "gone" });
  await app.waitFor("阶段");
  await app.press("Filter by tags");
  await app.waitFor("id:tag-filter-panel");
  await app.waitFor("id:tag-filter-label >> text:阶段");
  await app.press("id:tag-filter-label >> text:阶段");
  await app.waitFor("id:tag-filter-value");
  await app.press("id:tag-filter-value >> nth=0");
  await app.waitFor("修复移动端导航在 Safari 下的闪烁问题", { state: "gone" });
  await app.keyboard.press("escape");
  await app.waitFor("id:tag-filter-panel", { state: "gone" });
  await app.press("Filter by tags");
  await app.waitFor("id:tag-filter-panel");
  await app.press("id:tag-filter-clear");
  await app.keyboard.press("escape");
  await app.waitFor("id:tag-filter-panel", { state: "gone" });
  await app.wait(200);
  await app.press("Unfinished");
  await app.waitUntil(() => app.accessibility("Unfinished")?.selected === true);
  await app.waitFor("修复移动端导航在 Safari 下的闪烁问题");
  await app.press("Completed");
  await app.waitUntil(() => app.accessibility("Completed")?.selected === true);
  await app.waitFor("重构首页 Hero 区域的响应式布局");
  await app.keyboard.press("escape");
  await app.waitFor("Save tags", { state: "gone" });
  await app.press("项目: aurora-web");
  await app.waitFor("Edit tags");
  await app.keyboard.press("escape");
  await app.waitFor("Edit tags", { state: "gone" });
  await app.waitFor("id:task-tag-list", { state: "gone" });
  await app.press("Task actions");
  await app.waitFor("id:task-menu-panel");
  await app.press("Delete task");
  await app.waitFor("Delete this task?");
  await app.keyboard.press("escape");
  await app.waitFor("Delete this task?", { state: "gone" });
  await app.waitFor("重构首页 Hero 区域的响应式布局");
  await app.press("Task actions");
  await app.waitFor("id:task-menu-panel");
  await app.press("Delete task");
  await app.waitFor("Delete this task?");
  await app.press("role:dialog >> Delete task");
  await app.waitFor("重构首页 Hero 区域的响应式布局", { state: "gone" });
}, 45000);

test("shows a large stop square in the chat composer", async () => {
  const app = await open(appRoot, { platform: "macos", width: 1320, height: 860 });
  await installAgent(app, [["NOOKMOOR_DEMO_STEP_DELAY_MS", "6000"]]);
  await app.press("New conversation");
  await app.waitFor("text:Ask a question or drop files here…");
  await app.type("text:Ask a question or drop files here…", "测试停止按钮");
  await app.press("Send");
  await app.waitFor("id:chat-stop", { timeout: 10000 });
  const stop = app.layout("id:chat-stop");
  const glyph = app.layout("id:chat-stop-glyph");
  if (!stop || !glyph) throw new Error("Stop button and glyph must be measurable");
  expect(glyph.width).toBeGreaterThanOrEqual(18);
  expect(glyph.height).toBeGreaterThanOrEqual(18);
  expect(glyph.x).toBeGreaterThanOrEqual(stop.x);
  expect(glyph.x + glyph.width).toBeLessThanOrEqual(stop.x + stop.width + 1);
  expect(glyph.y).toBeGreaterThanOrEqual(stop.y);
  expect(glyph.y + glyph.height).toBeLessThanOrEqual(stop.y + stop.height + 1);
  await app.press("id:chat-stop");
}, 45000);
