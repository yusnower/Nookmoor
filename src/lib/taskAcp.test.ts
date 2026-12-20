import { describe, expect, it } from 'vitest';
import type { ChildAgent, Task, TaskStatus } from '../types';
import type { StreamDraft } from './streamStore';
import { activeTaskTurnToken, taskAcpSnapshot, taskChildStatus } from './taskAcp';

function child(id: string, status: ChildAgent['status']): ChildAgent {
  return {
    id,
    name: `Agent ${id}`,
    task: `Task ${id}`,
    status,
    logs: [`log ${id}`],
  };
}

function makeTask(overrides: Partial<Task> = {}): Task {
  return {
    id: 'task_1',
    botId: 'bot_1',
    title: 'Task',
    prompt: 'Prompt',
    messages: [],
    modelId: 'profile_opencode',
    status: 'running',
    createdAt: '2026-01-01T00:00:00.000Z',
    updatedAt: '2026-01-01T00:00:00.000Z',
    steps: [],
    plan: [],
    subagents: [],
    permissionHistory: [],
    ...overrides,
  };
}

function makeDraft(overrides: Partial<StreamDraft> = {}): StreamDraft {
  return {
    key: 'task:task_1',
    target: { kind: 'task', id: 'task_1' },
    running: true,
    cancelling: false,
    turnToken: 'turn-token-1',
    messageId: 'turn_2',
    startedAt: Date.now(),
    assistantText: '',
    reasoning: '',
    steps: [],
    plan: [],
    subagents: [],
    permission: null,
    decisions: [],
    meta: null,
    lastActivityAt: Date.now(),
    touched: false,
    ...overrides,
  };
}

describe('active turn token', () => {
  it('changes when a delayed stop confirmation would target a newer turn', () => {
    const task = makeTask({ status: 'running', startedAt: '2026-01-01T00:00:00.000Z' });
    const first = makeDraft({ turnToken: 'token_1', messageId: 'turn_1', startedAt: 100 });
    const sameTurnPermission = makeDraft({
      turnToken: 'token_1',
      messageId: 'turn_1',
      startedAt: 100,
      permission: null,
    });
    const nextTurn = makeDraft({ turnToken: 'token_2', messageId: 'turn_2', startedAt: 200 });
    expect(activeTaskTurnToken(task, first)).toBe(activeTaskTurnToken(task, sameTurnPermission));
    expect(activeTaskTurnToken(task, first)).not.toBe(activeTaskTurnToken(task, nextTurn));
  });

  it('keeps the turn identity when a primed queued draft starts running', () => {
    const task = makeTask({ status: 'queued' });
    const primed = makeDraft({ turnToken: 'token_1', messageId: undefined, startedAt: 100 });
    const started = makeDraft({ turnToken: 'token_1', messageId: 'turn_1', startedAt: 200 });
    expect(activeTaskTurnToken(task, primed)).toBe(activeTaskTurnToken(task, started));
  });

  it('falls back to a stable startedAt identity without using mutable status or updatedAt', () => {
    const task = makeTask({ status: 'running', startedAt: '2026-01-01T00:00:00.000Z' });
    const renamed = makeTask({
      status: 'queued',
      startedAt: '2026-01-01T00:00:00.000Z',
      updatedAt: '2026-12-31T23:59:59.000Z',
    });
    expect(activeTaskTurnToken(task, undefined)).toBe(activeTaskTurnToken(renamed, undefined));
    expect(activeTaskTurnToken(task, undefined)).toContain('2026-01-01T00:00:00.000Z');
    expect(activeTaskTurnToken(task, undefined)).not.toBe(
      activeTaskTurnToken({ ...task, startedAt: '2026-01-02T00:00:00.000Z' }, undefined),
    );
  });
});

describe('task child display status', () => {
  it.each<TaskStatus>(['running', 'waiting_approval', 'queued'])(
    'keeps running children while task status is %s',
    (status) => {
      const task = makeTask({ status });
      expect(taskChildStatus(task, child('a', 'running'), status)).toBe('running');
    },
  );

  it('settles a residual running child according to the finished turn outcome', () => {
    const stale = child('stale', 'running');
    expect(taskChildStatus(makeTask({ status: 'review' }), stale, 'review')).toBe('done');
    expect(taskChildStatus(makeTask({ status: 'done', stopReason: 'end_turn' }), stale, 'done')).toBe('done');
    expect(taskChildStatus(makeTask({ status: 'done', stopReason: 'manual' }), stale, 'done')).toBe('cancelled');
    expect(taskChildStatus(makeTask({ status: 'error' }), stale, 'error')).toBe('error');
    expect(taskChildStatus(makeTask({ status: 'cancelled' }), stale, 'cancelled')).toBe('cancelled');
  });

  it('never rewrites finished child statuses or logs in storage', () => {
    const done = child('done', 'done');
    const failed = child('failed', 'error');
    const cancelled = child('cancelled', 'cancelled');
    const task = makeTask({
      status: 'error',
      subagents: [done, failed, cancelled, child('stale', 'running')],
    });
    expect(taskChildStatus(task, done, 'error')).toBe('done');
    expect(taskChildStatus(task, failed, 'error')).toBe('error');
    expect(taskChildStatus(task, cancelled, 'error')).toBe('cancelled');
    expect(taskChildStatus(task, task.subagents![3], 'error')).toBe('error');
    expect(task.subagents![3].status).toBe('running');
    expect(task.subagents![3].logs).toEqual(['log stale']);
  });
});

describe('task ACP snapshot', () => {
  it('uses the live draft as the single source for mixed running child statuses', () => {
    const task = makeTask({
      status: 'running',
      subagents: [child('old', 'done')],
    });
    const draft = makeDraft({
      subagents: [child('a', 'done'), child('b', 'running'), child('c', 'running')],
    });
    const snapshot = taskAcpSnapshot(task, draft, 'running');
    expect(snapshot.subagents.map((c) => c.id)).toEqual(['a', 'b', 'c']);
    expect(snapshot.total).toBe(3);
    expect(snapshot.running).toBe(2);
    expect(snapshot.runningChildren.map((c) => c.id)).toEqual(['b', 'c']);
    expect(snapshot.mainRunning).toBe(true);
    expect(snapshot.activeSessions).toBe(3);
  });

  it('counts only the main ACP when a running turn has no subagents', () => {
    const snapshot = taskAcpSnapshot(makeTask({ status: 'running' }), makeDraft(), 'running');
    expect(snapshot.total).toBe(0);
    expect(snapshot.running).toBe(0);
    expect(snapshot.mainRunning).toBe(true);
    expect(snapshot.activeSessions).toBe(1);
  });

  it('does not fall back to the previous persisted turn while a new live draft is empty', () => {
    const previous = [child('old_1', 'done'), child('old_2', 'done')];
    const task = makeTask({ status: 'running', subagents: previous });
    const snapshot = taskAcpSnapshot(task, makeDraft({ messageId: 'turn_2', subagents: [] }), 'running');
    expect(snapshot.total).toBe(0);
    expect(snapshot.running).toBe(0);
    expect(snapshot.activeSessions).toBe(1);
  });

  it('replaces the previous round with the new draft instead of accumulating counts', () => {
    const task = makeTask({
      status: 'running',
      subagents: [child('old_1', 'done'), child('old_2', 'done')],
    });
    const snapshot = taskAcpSnapshot(
      task,
      makeDraft({ subagents: [child('new_1', 'running')] }),
      'running',
    );
    expect(snapshot.total).toBe(1);
    expect(snapshot.running).toBe(1);
    expect(snapshot.activeSessions).toBe(2);
  });

  it('treats a queued or freshly primed turn as having no live children', () => {
    const task = makeTask({
      status: 'queued',
      subagents: [child('stale_1', 'done'), child('stale_2', 'done')],
    });
    const snapshot = taskAcpSnapshot(
      task,
      makeDraft({ messageId: undefined, subagents: [] }),
      'queued',
    );
    expect(snapshot.subagents).toEqual([]);
    expect(snapshot.total).toBe(0);
    expect(snapshot.running).toBe(0);
    expect(snapshot.mainRunning).toBe(false);
    expect(snapshot.activeSessions).toBe(0);
  });

  it('zeroes residual running children for inactive tasks while keeping the persisted total', () => {
    const children = [child('a', 'done'), child('b', 'cancelled'), child('stale', 'running')];
    const task = makeTask({ status: 'review', subagents: children });
    const snapshot = taskAcpSnapshot(task, undefined, 'review');
    expect(snapshot.total).toBe(3);
    expect(snapshot.running).toBe(0);
    expect(snapshot.runningChildren).toEqual([]);
    expect(snapshot.mainRunning).toBe(false);
    expect(snapshot.activeSessions).toBe(0);
    expect(children.map((item) => taskChildStatus(task, item, 'review'))).toEqual([
      'done',
      'cancelled',
      'done',
    ]);
  });

  it('counts the main ACP as active while waiting for approval', () => {
    const task = makeTask({
      status: 'waiting_approval',
      subagents: [child('a', 'running')],
    });
    const snapshot = taskAcpSnapshot(task, undefined, 'waiting_approval');
    expect(snapshot.running).toBe(1);
    expect(snapshot.activeSessions).toBe(2);
  });

  it.each<TaskStatus>(['done', 'error', 'cancelled'])(
    'reports no active sessions for terminal status %s',
    (status) => {
      const task = makeTask({ status, subagents: [child('a', 'running')] });
      const snapshot = taskAcpSnapshot(task, undefined, status);
      expect(snapshot.total).toBe(1);
      expect(snapshot.running).toBe(0);
      expect(snapshot.activeSessions).toBe(0);
    },
  );
});
