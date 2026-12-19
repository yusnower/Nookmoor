import { t, formatNumber, meterLabel } from './i18n';
import { decimal } from './format';
import type { AppData, QuotaMeter, QuotaPool, UsageInfo } from '../types';

export interface UsageTotals {
  requests: number;
  inputTokens: number;
  outputTokens: number;
  cachedReadTokens: number;
  thoughtTokens: number;
  totalTokens: number;
}

export const EMPTY_USAGE_TOTALS: UsageTotals = {
  requests: 0,
  inputTokens: 0,
  outputTokens: 0,
  cachedReadTokens: 0,
  thoughtTokens: 0,
  totalTokens: 0,
};

const FIVE_HOURS_MS = 5 * 60 * 60 * 1000;
const SEVEN_DAYS_MS = 7 * 24 * 60 * 60 * 1000;

interface UsageEntry {
  createdAt: string;
  profileId: string;
  usage?: UsageInfo | null;
}

function addToTotals(totals: UsageTotals, usage: UsageInfo): void {
  totals.requests += 1;
  totals.inputTokens += usage.inputTokens ?? 0;
  totals.outputTokens += usage.outputTokens ?? 0;
  totals.cachedReadTokens += usage.cachedReadTokens ?? 0;
  totals.thoughtTokens += usage.thoughtTokens ?? 0;
  totals.totalTokens +=
    usage.totalTokens ?? (usage.inputTokens ?? 0) + (usage.outputTokens ?? 0);
}

/** Aggregates locally stored assistant message usage per profile (5-hour and 7-day windows). */
export function collectProfileUsage(
  data: AppData,
  profileId: string,
  now = Date.now(),
): { last5h: UsageTotals; last7d: UsageTotals } {
  const entries: UsageEntry[] = [];

  for (const conversation of data.conversations) {
    for (const message of conversation.messages) {
      if (message.role !== 'assistant' || !message.usage) continue;
      entries.push({
        createdAt: message.createdAt,
        profileId: message.agentId ?? conversation.modelId,
        usage: message.usage,
      });
    }
  }

  for (const [botId, thread] of Object.entries(data.botChats ?? {})) {
    const bot = data.bots.find((b) => b.id === botId);
    for (const message of thread.messages) {
      if (message.role !== 'assistant' || !message.usage) continue;
      entries.push({
        createdAt: message.createdAt,
        profileId: message.agentId ?? bot?.modelId ?? '',
        usage: message.usage,
      });
    }
  }

  for (const task of data.tasks) {
    for (const message of task.messages ?? []) {
      if (message.role !== 'assistant' || !message.usage) continue;
      entries.push({
        createdAt: message.createdAt,
        profileId: message.agentId ?? task.modelId,
        usage: message.usage,
      });
    }
  }

  const last5h: UsageTotals = { ...EMPTY_USAGE_TOTALS };
  const last7d: UsageTotals = { ...EMPTY_USAGE_TOTALS };
  for (const entry of entries) {
    if (entry.profileId !== profileId || !entry.usage) continue;
    const timestamp = Date.parse(entry.createdAt);
    if (!Number.isFinite(timestamp) || timestamp > now + 5 * 60 * 1000) continue;
    const age = now - timestamp;
    if (age <= SEVEN_DAYS_MS) addToTotals(last7d, entry.usage);
    if (age <= FIVE_HOURS_MS) addToTotals(last5h, entry.usage);
  }
  return { last5h, last7d };
}

/** Parse an ISO 8601 duration from ACP quota meters (PT5H / P7D / P1M) into a compact localized label. */
export function quotaWindowLabel(meter: Pick<QuotaMeter, 'window' | 'label' | 'meterId'>): string {
  const window = meter.window?.trim().toUpperCase() ?? '';
  let hours = /^PT(\d+)H$/.exec(window);
  if (hours) return t('quota.hours', { count: Number(hours[1]) });
  let minutes = /^PT(\d+)M$/.exec(window);
  if (minutes) return t('quota.minutes', { count: Number(minutes[1]) });
  let days = /^P(\d+)D$/.exec(window);
  if (days) return Number(days[1]) === 7 ? t('quota.week') : t('quota.days', { count: Number(days[1]) });
  if (window === 'P1M') return t('quota.month');
  return meter.label || meter.meterId;
}

export function quotaMeterLabel(meter: QuotaMeter): string {
  return meter.label ? meterLabel(meter.label) : quotaWindowLabel(meter) || meter.meterId;
}

export function meterPercent(meter: QuotaMeter): number | null {
  if (typeof meter.usedPercent === 'number' && Number.isFinite(meter.usedPercent)) {
    return meter.usedPercent;
  }
  if (
    typeof meter.used === 'number' &&
    typeof meter.limit === 'number' &&
    meter.limit > 0
  ) {
    return (meter.used / meter.limit) * 100;
  }
  if (
    typeof meter.limit === 'number' &&
    typeof meter.remaining === 'number' &&
    meter.limit > 0
  ) {
    return ((meter.limit - meter.remaining) / meter.limit) * 100;
  }
  return null;
}

export function flattenQuotaMeters(pools: QuotaPool[]): Array<{ pool: QuotaPool; meter: QuotaMeter }> {
  const rows: Array<{ pool: QuotaPool; meter: QuotaMeter }> = [];
  for (const pool of pools) {
    for (const meter of pool.meters) rows.push({ pool, meter });
  }
  return rows;
}

export function formatQuotaNumber(value: number): string {
  return formatNumber(value, { maximumFractionDigits: Math.abs(value) >= 100 ? 0 : 2 });
}

export function formatQuotaAmount(meter: QuotaMeter): string | null {
  const unit = meter.unit ? ` ${meter.unit}` : '';
  if (typeof meter.used === 'number' && typeof meter.limit === 'number') {
    return `${formatQuotaNumber(meter.used)} / ${formatQuotaNumber(meter.limit)}${unit}`;
  }
  if (typeof meter.remaining === 'number') {
    return t('quota.remaining', { amount: formatQuotaNumber(meter.remaining), unit });
  }
  if (typeof meter.limit === 'number') {
    return t('quota.limit', { amount: formatQuotaNumber(meter.limit), unit });
  }
  return null;
}

export function formatResetAt(iso?: string | null, now = Date.now()): string | null {
  if (!iso) return null;
  const at = Date.parse(iso);
  if (!Number.isFinite(at)) return null;
  const diff = at - now;
  if (diff <= 0) return t('quota.soon');
  const totalMinutes = Math.ceil(diff / 60_000);
  if (totalMinutes < 60) return t('quota.resetMinutes', { count: totalMinutes });
  const totalHours = Math.floor(diff / 3_600_000);
  if (totalHours < 24) {
    const minutes = Math.round((diff - totalHours * 3_600_000) / 60_000);
    return minutes > 0 && totalHours < 6
      ? t('quota.resetMixed', { hours: totalHours, minutes })
      : t('quota.resetHours', { count: totalHours });
  }
  const days = Math.ceil(diff / 86_400_000);
  return t('quota.resetDays', { count: days });
}

export function formatUsageTotals(totals: UsageTotals): string {
  if (totals.requests === 0) return t('usage.none');
  const compact = (value: number): string => {
    if (value >= 1_000_000) return `${decimal(value / 1_000_000, 1)}M`;
    if (value >= 1000) return `${decimal(value / 1000, value >= 10_000 ? 0 : 1)}k`;
    return String(value);
  };
  return t('usage.totals', { tokens: compact(totals.totalTokens), count: totals.requests });
}
