export const appRoot = new URL("../", import.meta.url).pathname;
import { App } from "nsh/test";

export const agent = new URL("../crates/core/fixtures/acp-demo-agent.mjs", import.meta.url).pathname;

export async function installAgent(app: App, extraEnv: [string, string][] = []) {
  await app.waitFor("Atlas");
  await app.press("Settings");
  await app.press("Add model");
  await app.type("text:e.g. Claude Code", "Fixture agent");
  await app.type("text:opencode / npx / node / /usr/local/bin/agent", "node");
  await app.type("text:acp\n--port 0", agent);
  for (const [index, [name, value]] of [["NOOKMOOR_TEST_WATCHDOG", "1"], ...extraEnv].entries()) {
    await app.press("Add variable");
    await app.scroll("Environment variables", 600);
    await app.type(`label:Name, e.g. ANTHROPIC_API_KEY ${index + 1}`, name);
    await app.type(`label:Value ${index + 1}`, value);
  }
  await app.press("Test connection");
  await app.waitUntil(
    () => app.texts().some((text) => text.includes("Nookmoor Demo Agent")),
    { timeout: 15000 },
  );
  await app.press("role:checkbox >> nth=1");
  await app.waitUntil(() => app.accessibility("role:checkbox >> nth=1")?.checked === "true");
  await app.press("role:dialog >> Add model");
  await app.waitFor("Make default", { state: "gone" });
  await app.waitFor("Fixture agent");
}

export async function useFixtureForForge(app: App) {
  await app.press("Bots");
  await app.press("Forge");
  await app.press("More bot actions");
  await app.waitFor("id:bot-actions-menu");
  await app.press("Edit bot");
  await app.waitFor("id:bot-model-trigger");
  await app.press("id:bot-model-trigger");
  await app.waitFor("id:select-menu");
  await app.press("Fixture agent");
  await app.waitFor("id:select-menu", { state: "gone" });
  await app.waitUntil(() => app.texts("id:bot-model-trigger").some((text) => text.includes("Fixture agent")));
  await app.press("Save changes");
  await app.waitFor("Save changes", { state: "gone" });
  await app.waitFor("Task board");
  await app.waitUntil(() => app.texts().some((text) => text.startsWith("Fixture agent ·")));
}
