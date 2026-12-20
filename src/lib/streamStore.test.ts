import { beforeEach, describe, expect, it } from 'vitest';
import type { AcpEvent, AcpTarget, ToolStep } from '../types';
import {
  applyStreamEvent,
  clearAllDrafts,
  clearDraft,
  clearDraftCancelling,
  markDraftCancelling,
  mergeStep,
  primeDraft,
  primeDraftIfIdle,
  streamKey,
  streamStore,
} from './streamStore';

const target: AcpTarget = { kind: 'task', id: 'task_1' };
const key = streamKey(target);

function draft() {
  return streamStore.state.drafts[key];
}

describe('streamStore', () => {
  beforeEach(() => clearAllDrafts());

  it('merges partial tool_call_update payloads without erasing known fields', () => {
    const base: ToolStep = {
      toolCallId: 'call_1',
      title: '修改 src/app.tsx',
      kind: 'edit',
      status: 'pending',
      locations: [{ path: 'src/app.tsx' }],
      rawInput: { path: 'src/app.tsx' },
    };
    const update = mergeStep([base], {
      toolCallId: 'call_1',
      title: '',
      kind: null,
      status: 'completed',
      rawOutput: 'done',
    });
    expect(update).toHaveLength(1);
    expect(update[0].title).toBe('修改 src/app.tsx');
    expect(update[0].kind).toBe('edit');
    expect(update[0].status).toBe('completed');
    expect(update[0].locations).toEqual([{ path: 'src/app.tsx' }]);
    expect(update[0].rawOutput).toBe('done');
  });

  it('replays a complete ACP turn into a single draft', () => {
    const events: AcpEvent[] = [
      { target, type: 'turn_started', messageId: 'm1', startedAt: new Date().toISOString(), agentName: 'OpenCode' },
      {
        target,
        type: 'session_ready',
        sessionId: 's1',
        meta: {
          configOptions: [{ id: 'model', name: '模型', category: 'model', type: 'select', currentValue: 'demo-2.5', options: [] }],
          agentName: 'OpenCode',
        },
      },
      { target, type: 'thought_delta', text: '先看项目。' },
      { target, type: 'plan', entries: [{ content: '定位文件', priority: 'high', status: 'in_progress' }] },
      { target, type: 'tool_call', toolCall: { toolCallId: 't1', title: '读取 AGENTS.md', kind: 'read', status: 'in_progress' } },
      { target, type: 'tool_call', toolCall: { toolCallId: 't1', title: '读取 AGENTS.md', kind: 'read', status: 'completed', rawOutput: 'ok' } },
      { target, type: 'message_delta', text: '你好，' },
      { target, type: 'message_delta', text: '世界。' },
    ];
    for (const event of events) applyStreamEvent(event);

    const current = draft();
    expect(current.running).toBe(true);
    expect(current.messageId).toBe('m1');
    expect(current.agentName).toBe('OpenCode');
    expect(current.reasoning).toBe('先看项目。');
    expect(current.assistantText).toBe('你好，世界。');
    expect(current.plan).toHaveLength(1);
    expect(current.steps).toHaveLength(1);
    expect(current.steps[0].status).toBe('completed');
    expect(current.steps[0].rawOutput).toBe('ok');
    expect(current.meta?.configOptions?.[0].id).toBe('model');
  });

  it('tracks permission requests and resolutions', () => {
    applyStreamEvent({ target, type: 'turn_started', messageId: 'm2', startedAt: new Date().toISOString() });
    applyStreamEvent({
      target,
      type: 'permission_request',
      request: {
        requestId: 'task:task_1#agent-1',
        toolCall: { title: '修改 src/a.tsx', kind: 'edit', locations: [{ path: 'src/a.tsx' }] },
        options: [
          { optionId: 'allow_once', name: '允许一次', kind: 'allow_once' },
          { optionId: 'reject_once', name: '拒绝', kind: 'reject_once' },
        ],
        createdAt: new Date().toISOString(),
      },
    });
    expect(draft().permission?.requestId).toBe('task:task_1#agent-1');

    applyStreamEvent({
      target,
      type: 'permission_resolved',
      requestId: 'task:task_1#agent-1',
      optionId: 'allow_once',
      optionName: '允许一次',
      cancelled: false,
    });
    expect(draft().permission).toBeNull();
    expect(draft().decisions).toHaveLength(1);
    expect(draft().decisions[0].optionId).toBe('allow_once');
  });

  it('ignores config updates for idle targets and applies them to active drafts', () => {
    applyStreamEvent({
      target,
      type: 'config_update',
      meta: { configOptions: [{ id: 'model', name: '模型', category: 'model', type: 'select', currentValue: 'demo-mini' }] },
    });
    expect(draft()).toBeUndefined();

    applyStreamEvent({ target, type: 'turn_started', messageId: 'm3', startedAt: new Date().toISOString() });
    applyStreamEvent({
      target,
      type: 'config_update',
      meta: { configOptions: [{ id: 'model', name: '模型', category: 'model', type: 'select', currentValue: 'demo-2.5-pro' }] },
    });
    expect(draft().meta?.configOptions?.[0].currentValue).toBe('demo-2.5-pro');
  });

  it('keeps a primed draft running until cleared and supports cancelling state', () => {
    primeDraft(target, 'local-message', 'OpenCode');
    expect(draft().running).toBe(true);
    expect(draft().agentName).toBe('OpenCode');
    markDraftCancelling(target);
    expect(draft().cancelling).toBe(true);
    clearDraftCancelling(target);
    expect(draft().cancelling).toBe(false);
    markDraftCancelling(target);
    clearDraft(target);
    expect(draft()).toBeUndefined();
  });

  it('never clears a newer queued-turn draft with an older turn_finished message id', () => {
    applyStreamEvent({ target, type: 'turn_started', messageId: 'turn-1', startedAt: new Date().toISOString() });
    applyStreamEvent({ target, type: 'turn_started', messageId: 'turn-2', startedAt: new Date().toISOString() });
    clearDraft(target, 'turn-1');
    expect(draft()?.messageId).toBe('turn-2');
    clearDraft(target, 'turn-2');
    expect(draft()).toBeUndefined();
  });

  it('does not overwrite an early live draft when priming after the request resolves', () => {
    applyStreamEvent({
      target,
      type: 'turn_started',
      messageId: 'early-turn',
      startedAt: new Date().toISOString(),
    });
    applyStreamEvent({ target, type: 'message_delta', text: '已开始的回复' });
    const liveToken = draft().turnToken;
    primeDraftIfIdle(target, undefined, 'OpenCode');
    expect(draft().messageId).toBe('early-turn');
    expect(draft().assistantText).toBe('已开始的回复');
    expect(draft().turnToken).toBe(liveToken);
    clearDraft(target, 'early-turn');
    expect(draft()).toBeUndefined();
  });

  it('keeps a local turn token through the first turn_started and rotates it on the next turn', () => {
    primeDraft(target, undefined, 'OpenCode');
    const primedToken = draft().turnToken;
    applyStreamEvent({
      target,
      type: 'turn_started',
      messageId: 'turn-1',
      startedAt: new Date().toISOString(),
    });
    expect(draft().turnToken).toBe(primedToken);
    expect(draft().messageId).toBe('turn-1');

    applyStreamEvent({
      target,
      type: 'turn_started',
      messageId: 'turn-2',
      startedAt: new Date().toISOString(),
    });
    expect(draft().turnToken).not.toBe(primedToken);
    expect(draft().messageId).toBe('turn-2');
  });

  it('never clears a primed newer draft with an older turn_finished message id', () => {
    applyStreamEvent({ target, type: 'turn_started', messageId: 'turn-1', startedAt: new Date().toISOString() });
    const primed = streamStore.state.drafts[key];
    expect(primed.messageId).toBe('turn-1');
    clearDraft(target, 'turn-1');
    primeDraft(target, undefined, 'OpenCode');
    const primedToken = draft().turnToken;
    clearDraft(target, 'turn-1');
    expect(draft()?.turnToken).toBe(primedToken);
  });

  it('only clears cancelling for the matching turn token', () => {
    primeDraft(target, undefined, 'OpenCode');
    const token = draft().turnToken;
    markDraftCancelling(target);
    clearDraftCancelling(target, 'different-turn-token');
    expect(draft().cancelling).toBe(true);
    clearDraftCancelling(target, token);
    expect(draft().cancelling).toBe(false);
  });

  it('tracks child ACP snapshots in the active draft and resets them per turn', () => {
    applyStreamEvent({ target, type: 'turn_started', messageId: 'm4', startedAt: new Date().toISOString() });
    applyStreamEvent({
      target,
      type: 'subagents',
      subagents: [
        {
          id: 'child_1',
          name: '代码检索',
          task: '定位登录页实现',
          status: 'running',
          progress: '读取 Login.tsx',
          logs: ['已派出子 ACP'],
        },
      ],
    });
    expect(draft().subagents).toHaveLength(1);
    expect(draft().subagents[0].name).toBe('代码检索');
    expect(draft().subagents[0].progress).toBe('读取 Login.tsx');

    applyStreamEvent({ target, type: 'turn_started', messageId: 'm5', startedAt: new Date().toISOString() });
    expect(draft().subagents).toEqual([]);
  });

  it('keys targets by kind and id so equal ids never collide', () => {
    expect(streamKey({ kind: 'task', id: 'x' })).toBe('task:x');
    expect(streamKey({ kind: 'bot_chat', id: 'x' })).toBe('bot_chat:x');
    expect(streamKey({ kind: 'conversation', id: 'x' })).toBe('conversation:x');
  });
});
