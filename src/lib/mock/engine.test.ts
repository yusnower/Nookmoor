import { describe, expect, it } from 'vitest';
import type { AgentProfile } from '../../types';
import { migratePreviewData } from './engine';
import { createSeedData } from './seed';

function legacyDemoProfile(): AgentProfile {
  return {
    id: 'profile_demo',
    name: 'Hive Demo Agent',
    description: 'legacy',
    command: 'node',
    args: ['scripts/acp-demo-agent.mjs'],
    env: [],
    proxy: '',
    accent: 'lime',
    enabled: true,
    isDemo: true,
    createdAt: new Date().toISOString(),
    updatedAt: new Date().toISOString(),
  };
}

describe('preview data migration', () => {
  it('removes the legacy test model and reassigns references to a real model', () => {
    const data = createSeedData();
    data.profiles = [legacyDemoProfile(), ...data.profiles.filter((p) => p.id !== 'profile_demo')];
    data.settings.defaultModelId = 'profile_demo';
    data.bots[0].modelId = 'profile_demo';
    data.tasks[0].modelId = 'profile_demo';
    data.conversations[0].modelId = 'profile_demo';
    data.conversations[0].meta = { agentName: 'Hive Demo Agent', configValues: { model: 'demo-2.5' } };
    data.conversations[0].messages[1] = {
      ...data.conversations[0].messages[1],
      agentName: 'Hive Demo Agent',
      agentId: 'profile_demo',
      modelName: 'Hive Demo 2.5',
    };

    expect(migratePreviewData(data)).toBe(true);

    expect(data.profiles.some((p) => p.id === 'profile_demo' || p.isDemo)).toBe(false);
    expect(data.profiles.some((p) => p.args.some((a) => a.includes('acp-demo-agent.mjs')))).toBe(false);
    expect(data.settings.defaultModelId).toBe('profile_opencode');
    expect(data.bots[0].modelId).toBe('profile_opencode');
    expect(data.tasks[0].modelId).toBe('profile_opencode');
    expect(data.conversations[0].modelId).toBe('profile_opencode');
    expect(data.conversations[0].meta).toBeNull();
    const migratedMessage = data.conversations[0].messages[1];
    expect(migratedMessage.agentName).toBeUndefined();
    expect(migratedMessage.agentId).toBeUndefined();
    expect(migratedMessage.modelName).toBeUndefined();
  });

  it('keeps a valid user-selected default and upgrades outdated adapter packages', () => {
    const data = createSeedData();
    data.profiles = [
      legacyDemoProfile(),
      ...data.profiles.filter((p) => p.id !== 'profile_demo'),
      {
        id: 'custom_codex',
        name: 'Codex',
        description: 'user configured',
        command: 'npx',
        args: ['-y', '@zed-industries/codex-acp'],
        env: [],
        proxy: 'http://127.0.0.1:7890',
        accent: 'ink',
        enabled: true,
        createdAt: new Date().toISOString(),
        updatedAt: new Date().toISOString(),
      },
    ];
    data.settings.defaultModelId = 'custom_codex';
    data.bots[0].modelId = 'profile_demo';

    expect(migratePreviewData(data)).toBe(true);

    const codex = data.profiles.find((p) => p.id === 'custom_codex');
    expect(codex?.command).toBe('codex-acp');
    expect(codex?.args).toEqual([]);
    expect(codex?.proxy).toBe('http://127.0.0.1:7890');
    expect(data.settings.defaultModelId).toBe('custom_codex');
    expect(data.bots[0].modelId).toBe('custom_codex');
  });

  it('restores real default profiles when only the legacy test model existed', () => {
    const data = createSeedData();
    data.profiles = [legacyDemoProfile()];
    data.settings.defaultModelId = 'profile_demo';
    data.bots.forEach((bot) => (bot.modelId = 'profile_demo'));

    expect(migratePreviewData(data)).toBe(true);

    const ids = data.profiles.map((p) => p.id);
    expect(ids).toEqual([
      'profile_opencode',
      'profile_codex',
      'profile_claude',
      'profile_gemini',
      'profile_kimi',
      'profile_minimax',
      'profile_antigravity',
    ]);
    expect(data.settings.defaultModelId).toBe('profile_opencode');
    expect(data.bots.every((bot) => bot.modelId === 'profile_opencode')).toBe(true);
  });

  it('migrates the official npx Codex adapter to the built-in adapter too', () => {
    const data = createSeedData();
    const codex = data.profiles.find((p) => p.id === 'profile_codex')!;
    codex.command = 'npx';
    codex.args = ['-y', '@agentclientprotocol/codex-acp'];
    codex.description = '通过官方 Codex ACP 适配器连接 OpenAI Codex（首次使用会由 npx 自动下载适配器）。';

    expect(migratePreviewData(data)).toBe(true);
    expect(codex.command).toBe('codex-acp');
    expect(codex.args).toEqual([]);
    expect(codex.description).toContain('内置 Codex ACP 适配器');
  });

  it('rebuilds task conversation history for tasks saved before messages existed', () => {
    const data = createSeedData();
    const task = data.tasks.find((t) => t.id === 'task_forge_safari')!;
    (task as { messages?: unknown }).messages = [];
    delete (task as { messages?: unknown }).messages;

    expect(migratePreviewData(data)).toBe(true);
    expect(task.messages.length).toBeGreaterThanOrEqual(2);
    expect(task.messages[0].content).toBe(task.prompt);
    expect(task.messages[1].status).toBe('error');
    expect(task.messages[1].error).toBe(task.error);
  });

  it('adds new agent profiles once for older preview data', () => {
    const data = createSeedData();
    const newIds = ['profile_kimi', 'profile_minimax', 'profile_antigravity'];
    data.profiles = data.profiles.filter((p) => !newIds.includes(p.id));
    data.settings.profilesRevision = 0;

    expect(migratePreviewData(data)).toBe(true);
    const ids = data.profiles.map((p) => p.id);
    for (const id of newIds) expect(ids).toContain(id);
    expect(data.settings.profilesRevision).toBe(2);
    expect(migratePreviewData(data)).toBe(false);
  });

  it('is a no-op for freshly seeded data', () => {
    const data = createSeedData();
    expect(migratePreviewData(data)).toBe(false);
  });
});
