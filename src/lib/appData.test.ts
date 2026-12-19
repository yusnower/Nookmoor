import { describe, expect, it } from 'vitest';
import { DEFAULT_MAX_CONCURRENT, profileMaxConcurrent } from './concurrency';
import { TASK_FILTERS, taskMatchesFilter } from './taskFilters';

describe('task filters', () => {
  it('defaults to unfinished tasks and excludes only done', () => {
    expect(TASK_FILTERS[0]).toEqual({ key: 'unfinished', label: 'Unfinished' });
    expect(taskMatchesFilter('done', 'unfinished')).toBe(false);
    for (const status of ['queued', 'running', 'waiting_approval', 'review', 'error', 'cancelled'] as const) {
      expect(taskMatchesFilter(status, 'unfinished')).toBe(true);
    }
  });

  it('keeps status-specific filters', () => {
    expect(taskMatchesFilter('queued', 'active')).toBe(true);
    expect(taskMatchesFilter('running', 'active')).toBe(true);
    expect(taskMatchesFilter('done', 'active')).toBe(false);
    expect(taskMatchesFilter('waiting_approval', 'approval')).toBe(true);
    expect(taskMatchesFilter('done', 'done')).toBe(true);
    expect(taskMatchesFilter('error', 'error')).toBe(true);
    expect(taskMatchesFilter('cancelled', 'error')).toBe(true);
    expect(taskMatchesFilter('review', 'done')).toBe(false);
    expect(taskMatchesFilter('review', 'active')).toBe(false);
  });
});

describe('per-agent concurrency limits', () => {
  it('defaults to 5 and clamps invalid values', () => {
    expect(DEFAULT_MAX_CONCURRENT).toBe(5);
    expect(profileMaxConcurrent(undefined)).toBe(5);
    expect(profileMaxConcurrent({})).toBe(5);
    expect(profileMaxConcurrent({ maxConcurrent: 0 })).toBe(5);
    expect(profileMaxConcurrent({ maxConcurrent: -3 })).toBe(5);
    expect(profileMaxConcurrent({ maxConcurrent: 2.4 })).toBe(2);
    expect(profileMaxConcurrent({ maxConcurrent: 99 })).toBe(64);
  });
});
