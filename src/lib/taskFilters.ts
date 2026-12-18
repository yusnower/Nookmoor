import type { TaskStatus } from '../types';

export type TaskFilterKey = 'unfinished' | 'active' | 'approval' | 'done' | 'error';

export const TASK_FILTERS: Array<{ key: TaskFilterKey; label: string }> = [
  { key: 'unfinished', label: '未完成' },
  { key: 'active', label: '进行中' },
  { key: 'approval', label: '待确认' },
  { key: 'done', label: '已完成' },
  { key: 'error', label: '异常' },
];

export function taskMatchesFilter(status: TaskStatus, filter: string): boolean {
  switch (filter) {
    case 'active':
      return status === 'running' || status === 'queued';
    case 'approval':
      return status === 'waiting_approval';
    case 'done':
      return status === 'done';
    case 'error':
      return status === 'error' || status === 'cancelled';
    case 'unfinished':
    default:
      return status !== 'done';
  }
}
