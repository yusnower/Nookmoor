import { expect, open, test } from "nsh/test";
import { agent, installAgent } from "./test-support";

test("edits, copies and deletes a model profile", async () => {
  const app = await open(".", { platform: "macos", width: 1320, height: 860 });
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
  await app.press("Fixture agent edited · More model actions");
  await app.press("Delete model");
  await app.waitFor("Delete “Fixture agent edited”?");
  await app.press("role:dialog >> Delete model");
  await app.waitFor("Fixture agent edited", { state: "gone" });
}, 45000);
