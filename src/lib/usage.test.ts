import { describe, expect, it } from 'vitest';
import type { ChatMessage, QuotaMeter, UsageInfo } from '../types';
import { createSeedData } from './mock/seed';
import {
  collectProfileUsage,
  flattenQuotaMeters,
  formatQuotaAmount,
  formatQuotaRemainingAmount,
  formatQuotaReset,
  formatRemainingPercent,
  formatResetAt,
  formatUsageTotals,
  meterPercent,
  meterRemainingPercent,
  quotaMeterLabel,
  quotaMeterTone,
  quotaWindowLabel,
} from './usage';

function usage(totalTokens: number, inputTokens = totalTokens - 100, outputTokens = 100): UsageInfo {
  return { totalTokens, inputTokens, outputTokens };
}

function assistant(id: string, createdAt: string, info: UsageInfo, agentId?: string): ChatMessage {
  return { id, role: 'assistant', content: 'ok', createdAt, usage: info, agentId };
}

describe('usage aggregation', () => {
  it('aggregates local assistant token usage per profile in 5-hour and 7-day windows', () => {
    const data = createSeedData();
    const now = Date.parse('2026-12-17T12:00:00.000Z');
    const iso = (hoursAgo: number) => new Date(now - hoursAgo * 3_600_000).toISOString();
    data.conversations = [
      {
        ...data.conversations[0],
        id: 'conv_usage',
        modelId: 'profile_codex',
        messages: [
          { id: 'u1', role: 'user', content: 'hi', createdAt: iso(1) },
          assistant('a1', iso(1), usage(1000), 'profile_codex'),
          assistant('a2', iso(6), usage(3000, 2500, 500), 'profile_codex'),
          assistant('a3', iso(24 * 8), usage(9000), 'profile_codex'),
          assistant('a4', iso(0.5), usage(700), 'profile_opencode'),
        ],
      },
    ];
    data.tasks = [];
    data.botChats = {};

    const codex = collectProfileUsage(data, 'profile_codex', now);
    expect(codex.last5h.requests).toBe(1);
    expect(codex.last5h.totalTokens).toBe(1000);
    expect(codex.last5h.outputTokens).toBe(100);
    expect(codex.last7d.requests).toBe(2);
    expect(codex.last7d.totalTokens).toBe(4000);
    expect(codex.last7d.inputTokens).toBe(3400);
    expect(codex.last7d.outputTokens).toBe(600);

    const opencode = collectProfileUsage(data, 'profile_opencode', now);
    expect(opencode.last5h.totalTokens).toBe(700);
    expect(opencode.last7d.totalTokens).toBe(700);
  });

  it('formats local usage totals', () => {
    expect(formatUsageTotals({ requests: 0, inputTokens: 0, outputTokens: 0, cachedReadTokens: 0, thoughtTokens: 0, totalTokens: 0 })).toBe('No requests yet');
    expect(
      formatUsageTotals({ requests: 3, inputTokens: 12_000, outputTokens: 2_000, cachedReadTokens: 0, thoughtTokens: 0, totalTokens: 14_000 }),
    ).toBe('14k tokens · Requests: 3');
  });
});

describe('quota meter helpers', () => {
  const meter: QuotaMeter = {
    meterId: 'primary',
    label: '5-hour limit',
    usedPercent: 42.5,
    window: 'PT5H',
    resetsAt: '2026-12-17T14:00:00.000Z',
    status: 'ok',
  };

  it('parses ACP window durations and labels', () => {
    expect(quotaWindowLabel(meter)).toBe('5h');
    expect(quotaWindowLabel({ meterId: 'w', window: 'P7D', label: 'Weekly limit' })).toBe('Week');
    expect(quotaWindowLabel({ meterId: 'm', window: 'P1M' })).toBe('Month');
    expect(quotaWindowLabel({ meterId: 'custom', label: 'Custom pool' })).toBe('Custom pool');
    expect(quotaMeterLabel(meter)).toBe('5-hour limit');
  });

  it('computes percentages from used/limit or remaining when usedPercent is absent', () => {
    expect(meterPercent(meter)).toBe(42.5);
    expect(meterPercent({ meterId: 'x', used: 20, limit: 50 })).toBe(40);
    expect(meterPercent({ meterId: 'x', limit: 100, remaining: 25 })).toBe(75);
    expect(meterPercent({ meterId: 'x', remaining: 12 })).toBeNull();
    expect(meterPercent({ meterId: 'x', usedPercent: Number.NaN })).toBeNull();
    expect(meterPercent({ meterId: 'x', used: Number.POSITIVE_INFINITY, limit: 10 })).toBeNull();
    expect(meterPercent({ meterId: 'x', limit: Number.POSITIVE_INFINITY, remaining: 10 })).toBeNull();
  });

  it('formats quota amounts, resets and flattens pools', () => {
    expect(formatQuotaAmount({ meterId: 'x', used: 5, limit: 20, unit: 'USD' })).toBe('5 / 20 USD');
    expect(formatQuotaAmount({ meterId: 'x', remaining: 12.5, unit: 'credits' })).toBe('12.5 credits left');
    const reset = formatResetAt('2026-12-17T14:00:00.000Z', Date.parse('2026-12-17T12:00:00.000Z'));
    expect(reset).toBe('Resets in 2h');
    expect(formatResetAt('2026-12-17T11:00:00.000Z', Date.parse('2026-12-17T12:00:00.000Z'))).toBe('Resets soon');
    const flat = flattenQuotaMeters([
      { poolId: 'p', meters: [meter, { meterId: 'secondary', label: 'Weekly limit' }] },
    ]);
    expect(flat).toHaveLength(2);
    expect(flat[1].meter.label).toBe('Weekly limit');
  });

  it('derives clamped remaining percentages from every supported meter shape', () => {
    expect(meterRemainingPercent(meter)).toBe(57.5);
    expect(meterRemainingPercent({ meterId: 'x', usedPercent: 90 })).toBe(10);
    expect(meterRemainingPercent({ meterId: 'x', used: 20, limit: 50 })).toBe(60);
    expect(meterRemainingPercent({ meterId: 'x', limit: 100, remaining: 25 })).toBe(25);
    expect(meterRemainingPercent({ meterId: 'x', usedPercent: 125 })).toBe(0);
    expect(meterRemainingPercent({ meterId: 'x', used: 120, limit: 100 })).toBe(0);
    expect(meterRemainingPercent({ meterId: 'x', usedPercent: -5 })).toBe(100);
    expect(meterRemainingPercent({ meterId: 'x', limit: 0, remaining: 0 })).toBeNull();
    expect(meterRemainingPercent({ meterId: 'x', remaining: 12 })).toBeNull();
    expect(meterRemainingPercent({ meterId: 'x' })).toBeNull();
    expect(meterRemainingPercent({ meterId: 'x', usedPercent: 99.6 })).toBeCloseTo(0.4);
    expect(meterRemainingPercent({ meterId: 'x', usedPercent: Number.NaN })).toBeNull();
  });

  it('formats tiny remaining percentages without hiding non-zero quota as 0%', () => {
    expect(formatRemainingPercent(10)).toBe('10%');
    expect(formatRemainingPercent(0)).toBe('0%');
    expect(formatRemainingPercent(0.4)).toBe('<1%');
    expect(formatRemainingPercent(99.6)).toBe('100%');
    expect(formatRemainingPercent(Number.NaN)).toBe('—');
    expect(formatRemainingPercent(Number.POSITIVE_INFINITY)).toBe('—');
  });

  it('formats amount-only meters with remaining semantics', () => {
    expect(formatQuotaRemainingAmount({ meterId: 'x', remaining: 12.5, unit: 'credits' })).toBe(
      '12.5 credits left',
    );
    expect(formatQuotaRemainingAmount({ meterId: 'x', used: 5, limit: 20, unit: 'USD' })).toBe(
      '15 USD left',
    );
    expect(formatQuotaRemainingAmount({ meterId: 'x', used: 25, limit: 20, unit: 'USD' })).toBe(
      '0 USD left',
    );
    expect(formatQuotaRemainingAmount({ meterId: 'x', limit: 20, unit: 'USD' })).toBe('Limit: 20 USD');
    expect(formatQuotaRemainingAmount({ meterId: 'x' })).toBeNull();
  });

  it('rounds reset countdowns cleanly across minute, hour and day boundaries', () => {
    const now = Date.parse('2026-12-17T12:00:00.000Z');
    const at = (ms: number) => new Date(now + ms).toISOString();
    const hour = 60 * 60_000;
    const day = 24 * hour;
    const texts = (ms: number) => formatQuotaReset(at(ms), now);
    expect(texts(30_000).full).toBe('Resets in 1m');
    expect(texts(59 * 60_000 + 31_000).full).toBe('Resets in 1h');
    expect(texts(60 * 60_000).full).toBe('Resets in 1h');
    expect(texts(90 * 60_000)).toEqual({ full: 'Resets in 1h 30m', compact: 'Resets in 2h', short: '2h' });
    expect(texts(6 * hour + 31 * 60_000).full).toBe('Resets in 7h');
    expect(texts(23 * hour + 31 * 60_000).full).toBe('Resets in 1d');
    expect(texts(24 * hour).full).toBe('Resets in 1d');
    expect(texts(25 * hour).full).toBe('Resets in 2d');
    expect(texts(35 * hour).full).toBe('Resets in 2d');
    expect(texts(48 * hour).full).toBe('Resets in 2d');
    expect(texts(49 * hour).full).toBe('Resets in 3d');
    expect(texts(5 * day).compact).toBe('Resets in 5d');
    expect(texts(5 * day).short).toBe('5d');
    expect(texts(24 * hour).short).toBe('1d');
    expect(texts(3 * hour).short).toBe('3h');
    expect(texts(45 * 60_000).short).toBe('45min');
    expect(texts(6 * hour + 31 * 60_000).short).toBe('7h');
    expect(formatQuotaReset(undefined, now)).toEqual({ full: null, compact: null, short: null });
    expect(formatQuotaReset('not-a-date', now)).toEqual({ full: null, compact: null, short: null });
    expect(formatQuotaReset(at(0), now)).toEqual({ full: null, compact: null, short: null });
    expect(formatQuotaReset(at(-1), now)).toEqual({ full: null, compact: null, short: null });
  });

  it('keeps formatResetAt legacy display behavior for the Settings usage page', () => {
    const now = Date.parse('2026-12-17T12:00:00.000Z');
    const at = (ms: number) => new Date(now + ms).toISOString();
    const hour = 60 * 60_000;
    expect(formatResetAt(at(2 * hour), now)).toBe('Resets in 2h');
    expect(formatResetAt(at(23 * hour + 31 * 60_000), now)).toBe('Resets in 23h');
    expect(formatResetAt(at(-hour), now)).toBe('Resets soon');
    expect(formatResetAt(undefined, now)).toBeNull();
    expect(formatResetAt('bad', now)).toBeNull();
  });

  it('keeps upstream status and adds time-aware warnings without over-alerting', () => {
    const now = Date.parse('2026-12-17T12:00:00.000Z');
    const at = (ms: number) => new Date(now + ms).toISOString();
    const day = 24 * 60 * 60_000;
    expect(quotaMeterTone({ meterId: 'x', usedPercent: 90, resetsAt: at(5 * day) }, 'available', 10, now)).toBe('warning');
    expect(quotaMeterTone({ meterId: 'x', usedPercent: 90, resetsAt: at(25 * 60 * 60_000) }, 'available', 10, now)).toBe('warning');
    expect(quotaMeterTone({ meterId: 'x', usedPercent: 90, resetsAt: at(day) }, 'available', 10, now)).toBe('ok');
    expect(quotaMeterTone({ meterId: 'x', usedPercent: 99.6, resetsAt: at(5 * day) }, 'available', 0.4, now)).toBe('warning');
    expect(quotaMeterTone({ meterId: 'x', usedPercent: 70, resetsAt: at(5 * day) }, 'available', 30, now)).toBe('ok');
    expect(quotaMeterTone({ meterId: 'x', usedPercent: 95, resetsAt: at(60 * 60_000) }, 'available', 5, now)).toBe('ok');
    expect(quotaMeterTone({ meterId: 'x', usedPercent: 90 }, 'available', 10, now)).toBe('ok');
    expect(quotaMeterTone({ meterId: 'x', usedPercent: 90, resetsAt: 'bad' }, 'available', 10, now)).toBe('ok');
    expect(quotaMeterTone({ meterId: 'x', usedPercent: 10, status: 'warning' }, 'available', 90, now)).toBe('warning');
    expect(quotaMeterTone({ meterId: 'x', usedPercent: 10, status: 'exceeded' }, 'available', 90, now)).toBe('exceeded');
    expect(quotaMeterTone({ meterId: 'x', usedPercent: 10 }, 'exhausted', 90, now)).toBe('exceeded');
    expect(quotaMeterTone({ meterId: 'x', usedPercent: 100 }, 'available', 0, now)).toBe('exceeded');
  });
});
