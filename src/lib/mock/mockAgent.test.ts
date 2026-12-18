import { describe, expect, it } from 'vitest';
import type { AcpEvent, AcpTarget, PermissionDecision, PermissionOption, SessionMeta, ToolCallPreview } from '../../types';
import {
  effectiveDemoMeta,
  runMockTurn,
  type MockTurnHooks,
  type MockTurnInput,
} from './mockAgent';

const target: AcpTarget = { kind: 'task', id: 'task_test' };

function baseInput(overrides: Partial<MockTurnInput> = {}): MockTurnInput {
  return {
    target,
    mode: 'task',
    profileName: 'OpenCode',
    prompt: '梳理用户访谈里的核心痛点',
    projectPath: '/Users/demo/Nookmoor/atlas-research',
    botName: 'Atlas',
    botRole: '产品与用户研究搭档',
    meta: effectiveDemoMeta(null),
    attachmentNames: [],
    ...overrides,
  };
}

function makeHooks(options: {
  permission?: (toolCall: ToolCallPreview, opts: PermissionOption[]) => PermissionDecision['optionId'];
  cancelsAt?: number;
} = {}) {
  const events: AcpEvent[] = [];
  const permissionCalls: Array<{ toolCall: ToolCallPreview; options: PermissionOption[] }> = [];
  let sleepCount = 0;
  let cancelled = false;
  const hooks: MockTurnHooks = {
    emit: (event) => events.push(event),
    isCancelled: () => cancelled || (options.cancelsAt !== undefined && sleepCount >= options.cancelsAt),
    sleep: async () => {
      sleepCount += 1;
      if (options.cancelsAt !== undefined && sleepCount >= options.cancelsAt) cancelled = true;
    },
    requestPermission: async (toolCall, opts) => {
      permissionCalls.push({ toolCall, options: opts });
      const optionId = options.permission ? options.permission(toolCall, opts) : 'allow_once';
      const option = opts.find((o) => o.optionId === optionId);
      return {
        requestId: 'perm_test',
        optionId,
        optionName: option?.name ?? optionId,
        cancelled: optionId === null,
        decidedAt: new Date().toISOString(),
      };
    },
  };
  return { hooks, events, permissionCalls };
}

describe('mock ACP agent', () => {
  it('keeps profile-specific model catalogs and overrides in session meta', () => {
    const codexMeta = effectiveDemoMeta({
      ...effectiveDemoMeta(null),
      agentName: 'Codex',
      profileId: 'profile_codex',
      configOptions: [
        {
          id: 'model',
          name: '模型',
          category: 'model',
          type: 'select',
          currentValue: 'gpt-5-codex',
          options: [
            { value: 'gpt-5-codex', name: 'GPT-5 Codex' },
            { value: 'gpt-5-codex-mini', name: 'GPT-5 Codex Mini' },
          ],
        },
        {
          id: 'reasoning_effort',
          name: 'Reasoning effort',
          category: 'thought_level',
          type: 'select',
          currentValue: 'low',
          options: [
            { value: 'low', name: 'Low' },
            { value: 'xhigh', name: 'Xhigh' },
          ],
        },
      ],
      configValues: { model: 'gpt-5-codex-mini', reasoning_effort: 'xhigh' },
    });
    const model = codexMeta.configOptions?.find((o) => o.id === 'model');
    expect(model?.currentValue).toBe('gpt-5-codex-mini');
    expect(model?.options?.map((o) => ('value' in o ? o.value : o.group))).toEqual([
      'gpt-5-codex',
      'gpt-5-codex-mini',
    ]);
    const weight = codexMeta.configOptions?.find((o) => o.category === 'thought_level');
    expect(weight?.id).toBe('reasoning_effort');
    expect(weight?.currentValue).toBe('xhigh');
    expect(codexMeta.configValues?.reasoning_effort).toBe('xhigh');
    expect(codexMeta.profileId).toBe('profile_codex');
    expect(codexMeta.agentName).toBe('Codex');
  });

  it('answers a short greeting quickly without tool calls or permission prompts', async () => {
    const { hooks, events, permissionCalls } = makeHooks();
    const result = await runMockTurn(
      baseInput({ mode: 'bot_chat', prompt: '你好', botName: 'Atlas', botRole: '产品与用户研究搭档' }),
      hooks,
    );
    expect(result.stopReason).toBe('end_turn');
    expect(result.text).toContain('Atlas');
    expect(result.steps).toHaveLength(0);
    expect(permissionCalls).toHaveLength(0);
    expect(events.filter((e) => e.type === 'message_delta').length).toBeGreaterThan(0);
  });

  it('completes a research task without asking for permission', async () => {
    const { hooks, events, permissionCalls } = makeHooks();
    const result = await runMockTurn(baseInput(), hooks);
    expect(result.stopReason).toBe('end_turn');
    expect(result.text).toContain('访谈');
    expect(result.steps).toHaveLength(3);
    expect(result.steps.every((step) => step.status === 'completed')).toBe(true);
    expect(result.plan).toHaveLength(4);
    expect(result.plan.every((entry) => entry.status === 'completed')).toBe(true);
    expect(permissionCalls).toHaveLength(0);
    const types = new Set(events.map((e) => e.type));
    expect(types.has('thought_delta')).toBe(true);
    expect(types.has('plan')).toBe(true);
    expect(types.has('tool_call')).toBe(true);
    expect(types.has('message_delta')).toBe(true);
    expect(types.has('subagents')).toBe(true);
    expect(result.subagents).toHaveLength(3);
    expect(result.subagents.every((child) => child.status === 'done')).toBe(true);
    expect(result.subagents.map((child) => child.name)).toEqual(['资料检索', '要点归纳', '结论复核']);
    expect(result.subagents.every((child) => (child.logs ?? []).length >= 2)).toBe(true);
    const childEvents = events.filter((e) => e.type === 'subagents');
    expect(childEvents.length).toBeGreaterThan(2);
    const firstSnapshot = childEvents[0] as Extract<AcpEvent, { type: 'subagents' }>;
    expect(firstSnapshot.subagents.every((child) => child.status === 'running')).toBe(true);
    expect(result.usage?.totalTokens).toBeGreaterThan(0);
  });

  it('marks running child ACPs as cancelled when the turn is stopped', async () => {
    const { hooks } = makeHooks({ cancelsAt: 7 });
    const result = await runMockTurn(baseInput(), hooks);
    expect(result.stopReason).toBe('cancelled');
    expect(result.subagents.length).toBeGreaterThan(0);
    expect(result.subagents.some((child) => child.status === 'cancelled')).toBe(true);
    expect(result.subagents.every((child) => child.status !== 'running')).toBe(true);
  });

  it('requests permission before editing files and finishes after approval', async () => {
    const { hooks, events, permissionCalls } = makeHooks();
    const result = await runMockTurn(
      baseInput({
        prompt: '修复登录页按钮遮挡问题，并补上加载状态',
        botName: 'Forge',
        botRole: '前端工程与体验实现',
        projectPath: '/Users/demo/Nookmoor/aurora-web',
      }),
      hooks,
    );
    expect(permissionCalls).toHaveLength(1);
    expect(permissionCalls[0].options.map((o) => o.kind)).toEqual(['allow_once', 'allow_always', 'reject_once']);
    expect(permissionCalls[0].toolCall.kind).toBe('edit');
    expect(result.stopReason).toBe('end_turn');
    expect(result.text).toContain('已完成任务');
    expect(result.steps).toHaveLength(4);
    expect(result.steps.find((s) => s.kind === 'edit')?.status).toBe('completed');
    expect(result.permissionHistory).toHaveLength(1);
    expect(result.permissionHistory[0].decision?.optionId).toBe('allow_once');
    expect(events.some((e) => e.type === 'permission_request')).toBe(false);
    expect(events.filter((e) => e.type === 'tool_call').length).toBeGreaterThanOrEqual(6);
  });

  it('respects a rejected permission and reports that files were untouched', async () => {
    const { hooks } = makeHooks({ permission: () => 'reject_once' });
    const result = await runMockTurn(
      baseInput({
        prompt: '修复首页按钮样式问题',
        botName: 'Forge',
        botRole: '前端工程与体验实现',
        projectPath: '/Users/demo/Nookmoor/aurora-web',
      }),
      hooks,
    );
    expect(result.stopReason).toBe('end_turn');
    expect(result.text).toContain('没有执行写入操作');
    expect(result.steps.find((s) => s.kind === 'edit')?.status).toBe('failed');
    expect(result.plan.at(-1)?.status).toBe('pending');
    expect(result.permissionHistory[0].decision?.optionId).toBe('reject_once');
  });

  it('returns a cancelled outcome when the permission decision is cancelled', async () => {
    const { hooks } = makeHooks({ permission: () => null });
    const result = await runMockTurn(
      baseInput({
        prompt: '重构首页 Hero 布局',
        botName: 'Forge',
        botRole: '前端工程与体验实现',
        projectPath: '/Users/demo/Nookmoor/aurora-web',
      }),
      hooks,
    );
    expect(result.stopReason).toBe('cancelled');
    expect(result.usage).toBeNull();
  });

  it('stops promptly when cancelled mid-turn', async () => {
    const { hooks } = makeHooks({ cancelsAt: 3 });
    const result = await runMockTurn(baseInput(), hooks);
    expect(result.stopReason).toBe('cancelled');
  });

  it('answers general chat without requiring a project frame', async () => {
    const { hooks, permissionCalls } = makeHooks();
    const result = await runMockTurn(
      baseInput({
        mode: 'chat',
        prompt: '我们在做一个桌面端 Agent 工作台，Tauri 2 和 Electron 该怎么选？',
        projectPath: null,
        botName: null,
        botRole: null,
      }),
      hooks,
    );
    expect(permissionCalls).toHaveLength(0);
    expect(result.stopReason).toBe('end_turn');
    expect(result.text).toContain('Tauri 2');
    expect(result.text).toContain('Electron');
  });

  it('applies saved config values over demo defaults', () => {
    const saved: SessionMeta = { configValues: { model: 'demo-2.5-pro', thought_level: 'high' } };
    const meta = effectiveDemoMeta(saved);
    const model = meta.configOptions?.find((o) => o.id === 'model');
    const thought = meta.configOptions?.find((o) => o.id === 'thought_level');
    const mode = meta.configOptions?.find((o) => o.id === 'mode');
    expect(model?.currentValue).toBe('demo-2.5-pro');
    expect(thought?.currentValue).toBe('high');
    expect(mode?.currentValue).toBe('balanced');
    expect(meta.configValues).toMatchObject({ model: 'demo-2.5-pro', thought_level: 'high', mode: 'balanced' });
  });

  it('ignores unknown saved config values', () => {
    const meta = effectiveDemoMeta({ configValues: { model: 'not-a-model' } });
    expect(meta.configOptions?.find((o) => o.id === 'model')?.currentValue).toBe('demo-2.5');
  });
});
