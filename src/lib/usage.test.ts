import { describe, expect, it } from 'vitest';
import type { ChatMessage, QuotaMeter, UsageInfo } from '../types';
import { createSeedData } from './mock/seed';
import {
  collectProfileUsage,
  flattenQuotaMeters,
  formatQuotaAmount,
  formatResetAt,
  formatUsageTotals,
  meterPercent,
  quotaMeterLabel,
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
});
