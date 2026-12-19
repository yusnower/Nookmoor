import { t } from './i18n';
import type { TaskStatus } from '../types';

export type TaskFilterKey = 'unfinished' | 'active' | 'approval' | 'done' | 'error';

export const TASK_FILTERS: Array<{ key: TaskFilterKey; label: string }> = [
  { key: 'unfinished', get label() { return t('status.unfinished'); } },
  { key: 'active', get label() { return t('status.active'); } },
  { key: 'approval', get label() { return t('status.approval'); } },
  { key: 'done', get label() { return t('status.done'); } },
  { key: 'error', get label() { return t('status.error'); } },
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
