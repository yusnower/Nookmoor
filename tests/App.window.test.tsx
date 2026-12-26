import { expect, open, test } from "nsh/test";
import { appRoot } from "./test-support";

test("restores the same main window on reopen", async () => {
  const app = await open(appRoot, {
    platform: "macos",
    width: 1320,
    height: 860,
  });
  await app.waitFor("Atlas");
  const window = app.window("main");
  await window.pressClose();
  expect(window.state()?.minimized).toBe(true);
  await app.reopen();
  expect(window.state()?.minimized).toBe(false);
  expect(app.texts()).toContain("Atlas");
  expect(app.quit()).toBe(false);
});
