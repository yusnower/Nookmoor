import type { ChildAgent, ChildAgentStatus, Task, TaskStatus } from '../types';
import type { StreamDraft } from './streamStore';

export interface TaskAcpSnapshot {
  /** Current (or most recent) turn's subagents, shared by the card and detail drawer. */
  subagents: ChildAgent[];
  /** Total subagents dispatched by the current/most recent turn. */
  total: number;
  /** Running subagents in the current/most recent turn. */
  running: number;
  runningChildren: ChildAgent[];
  /** Whether the main ACP turn itself is active. */
  mainRunning: boolean;
  /** Active ACP sessions including the main ACP (main + running subagents). */
  activeSessions: number;
}

/** Derive the displayed child status when a finished task still holds a stale running child. */
export function taskChildStatus(task: Task, child: ChildAgent, status: TaskStatus): ChildAgentStatus {
  if (child.status !== 'running') return child.status;
  switch (status) {
    case 'running':
    case 'waiting_approval':
    case 'queued':
      return 'running';
    case 'review':
    case 'done':
      if (status === 'done' && task.stopReason === 'manual') return 'cancelled';
      return 'done';
    case 'error':
      return 'error';
    case 'cancelled':
      return 'cancelled';
  }
}

/** Identifies the active turn so a delayed stop confirmation cannot cancel a newer turn. */
export function activeTaskTurnToken(task: Task, draft?: StreamDraft | null): string {
  if (draft?.running) return `draft:${draft.turnToken}`;
  return `task:${task.id}:${task.startedAt ?? task.sessionId ?? ''}`;
}

export function taskAcpSnapshot(
  task: Task,
  draft: StreamDraft | null | undefined,
  status: TaskStatus,
): TaskAcpSnapshot {
  const mainRunning = status === 'running' || status === 'waiting_approval';
  // A queued turn has not started and a live draft is the single source of truth for the
  // current turn, even while its child list is still empty or the persisted snapshot is old.
  const subagents =
    status === 'queued' ? [] : draft?.running ? draft.subagents : task.subagents ?? [];
  const runningChildren = subagents.filter(
    (child) => taskChildStatus(task, child, status) === 'running',
  );
  return {
    subagents,
    total: subagents.length,
    running: runningChildren.length,
    runningChildren,
    mainRunning,
    activeSessions: (mainRunning ? 1 : 0) + runningChildren.length,
  };
}
