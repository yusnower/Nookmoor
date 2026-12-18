import { describe, expect, it } from 'vitest';
import { createSeedData, DEMO_META } from './seed';

describe('demo seed data', () => {
  const data = createSeedData();

  it('ships multiple project-bound bots', () => {
    expect(data.bots.length).toBeGreaterThanOrEqual(2);
    for (const bot of data.bots) {
      expect(bot.projectPath.startsWith('~/Nookmoor/')).toBe(true);
      expect(bot.protocol.length).toBeGreaterThan(20);
      expect(data.botChats[bot.id]).toBeDefined();
      expect(data.profiles.some((p) => p.id === bot.modelId)).toBe(true);
    }
  });

  it('seeds completed, error and conversation history for a rich first launch', () => {
    expect(data.tasks.some((t) => t.status === 'done' && (t.result?.length ?? 0) > 80)).toBe(true);
    expect(data.tasks.some((t) => t.status === 'error' && !!t.error)).toBe(true);
    expect(data.tasks.every((t) => data.bots.some((b) => b.id === t.botId))).toBe(true);
    expect(data.conversations.length).toBeGreaterThanOrEqual(2);
    expect(data.conversations.every((c) => c.messages.length > 0)).toBe(true);
  });

  it('ships real ACP agent presets without any built-in test model', () => {
    expect(data.profiles.some((p) => p.isDemo || p.id === 'profile_demo')).toBe(false);
    expect(data.profiles.some((p) => p.args.some((a) => a.includes('acp-demo-agent.mjs')))).toBe(false);

    const opencode = data.profiles.find((p) => p.name === 'OpenCode');
    expect(opencode).toBeDefined();
    expect(opencode?.command).toBe('opencode');
    expect(opencode?.args).toEqual(['acp']);
    expect(data.settings.defaultModelId).toBe(opencode?.id);

    const codex = data.profiles.find((p) => p.name === 'Codex');
    expect(codex?.command).toBe('codex-acp');
    expect(codex?.args).toEqual([]);
    expect(codex?.cachedMeta).toBeTruthy();
    expect(codex?.cachedMeta?.configOptions?.find((o) => o.id === 'model')?.currentValue).toBe('gpt-5-codex');
    expect(codex?.cachedMeta?.configOptions?.find((o) => o.category === 'thought_level')?.id).toBe('reasoning_effort');
    expect(data.profiles.every((p) => p.cachedMeta?.configOptions?.some((o) => o.id === 'model'))).toBe(true);
    expect(data.profiles.every((p) => !!p.cachedMetaUpdatedAt)).toBe(true);
    expect(data.profiles.filter((p) => p.enabled).length).toBeGreaterThan(1);

    const kimi = data.profiles.find((p) => p.id === 'profile_kimi');
    expect(kimi?.command).toBe('kimi');
    expect(kimi?.args).toEqual(['acp']);
    const minimax = data.profiles.find((p) => p.id === 'profile_minimax');
    expect(minimax?.command).toBe('mcode');
    expect(minimax?.args).toEqual(['acp']);
    const antigravity = data.profiles.find((p) => p.id === 'profile_antigravity');
    expect(antigravity?.name).toBe('反重力');
    expect(antigravity?.command).toBe('agy');
    expect(antigravity?.args).toEqual(['acp']);
  });

  it('seeds every task with a persistent conversation history', () => {
    for (const task of data.tasks) {
      expect(task.messages.length).toBeGreaterThanOrEqual(2);
      expect(task.messages[0].role).toBe('user');
      expect(task.messages[0].content).toBe(task.prompt);
      expect(task.messages.at(-1)?.role).toBe('assistant');
    }
  });

  it('exposes native model / effort / mode options in preview session meta', () => {
    const ids = (DEMO_META.configOptions ?? []).map((o) => o.id);
    expect(ids).toEqual(['model', 'effort', 'mode']);
    const model = DEMO_META.configOptions?.find((o) => o.id === 'model');
    expect(model?.options?.length).toBeGreaterThanOrEqual(3);
    const effort = DEMO_META.configOptions?.find((o) => o.id === 'effort');
    expect(effort?.options?.map((o) => ('value' in o ? o.name : o.group))).toEqual([
      'None',
      'Low',
      'High',
      'Max',
      'Default',
    ]);
  });

  it('keeps seed data independent between calls', () => {
    const copy = createSeedData();
    copy.bots[0].name = 'Changed';
    expect(data.bots[0].name).not.toBe('Changed');
  });
});
