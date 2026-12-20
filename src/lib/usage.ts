import { t, formatNumber, formatPercent, meterLabel } from './i18n';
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
    Number.isFinite(meter.used) &&
    typeof meter.limit === 'number' &&
    Number.isFinite(meter.limit) &&
    meter.limit > 0
  ) {
    return (meter.used / meter.limit) * 100;
  }
  if (
    typeof meter.limit === 'number' &&
    Number.isFinite(meter.limit) &&
    typeof meter.remaining === 'number' &&
    Number.isFinite(meter.remaining) &&
    meter.limit > 0
  ) {
    return ((meter.limit - meter.remaining) / meter.limit) * 100;
  }
  return null;
}

/** Convert meterPercent's used semantics into a clamped remaining percentage. */
export function meterRemainingPercent(meter: QuotaMeter, used = meterPercent(meter)): number | null {
  if (used === null || !Number.isFinite(used)) return null;
  return Math.min(100, Math.max(0, 100 - used));
}

/** Format a remaining percentage without showing non-zero values as a misleading 0%. */
export function formatRemainingPercent(percent: number): string {
  if (!Number.isFinite(percent)) return '—';
  const clamped = Math.min(100, Math.max(0, percent));
  if (clamped > 0 && clamped < 0.5) return `<${formatPercent(1)}`;
  return formatPercent(clamped);
}

export type QuotaTone = 'ok' | 'warning' | 'exceeded';

const LOW_REMAINING_PERCENT = 25;
const LONG_RESET_WINDOW_MS = 24 * 60 * 60 * 1000;

/** Keep upstream status authoritative; only add a warning for scarce quota over a long reset window. */
export function quotaMeterTone(
  meter: QuotaMeter,
  poolState: string | null | undefined,
  remainingPercent: number | null,
  now = Date.now(),
): QuotaTone {
  if (
    meter.status === 'exceeded' ||
    poolState === 'exhausted' ||
    (remainingPercent !== null && remainingPercent <= 0)
  ) {
    return 'exceeded';
  }
  if (meter.status === 'warning') return 'warning';
  const resetMs = resetRemainingMs(meter.resetsAt, now);
  if (
    remainingPercent !== null &&
    remainingPercent <= LOW_REMAINING_PERCENT &&
    resetMs !== null &&
    resetMs > LONG_RESET_WINDOW_MS
  ) {
    return 'warning';
  }
  return 'ok';
}

/** Remaining amount text for meters that do not expose a percentage. */
export function formatQuotaRemainingAmount(meter: QuotaMeter): string | null {
  const unit = meter.unit ? ` ${meter.unit}` : '';
  if (typeof meter.remaining === 'number' && Number.isFinite(meter.remaining)) {
    return t('quota.remaining', { amount: formatQuotaNumber(meter.remaining), unit });
  }
  if (
    typeof meter.used === 'number' &&
    typeof meter.limit === 'number' &&
    Number.isFinite(meter.used) &&
    Number.isFinite(meter.limit)
  ) {
    return t('quota.remaining', {
      amount: formatQuotaNumber(Math.max(0, meter.limit - meter.used)),
      unit,
    });
  }
  return formatQuotaAmount(meter);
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

function resetRemainingMs(iso?: string | null, now = Date.now()): number | null {
  if (!iso) return null;
  const at = Date.parse(iso);
  if (!Number.isFinite(at)) return null;
  const diff = at - now;
  return diff > 0 ? diff : null;
}

type ResetCountdown =
  | { kind: 'minutes'; minutes: number }
  | { kind: 'hours'; hours: number }
  | { kind: 'mixed'; hours: number; minutes: number }
  | { kind: 'days'; days: number };

function resetCountdown(diff: number): ResetCountdown {
  const totalMinutes = Math.max(1, Math.round(diff / 60_000));
  if (totalMinutes < 60) return { kind: 'minutes', minutes: totalMinutes };
  if (totalMinutes < 24 * 60) {
    const rawHours = Math.floor(totalMinutes / 60);
    const minutes = totalMinutes % 60;
    if (rawHours < 6 && minutes > 0) return { kind: 'mixed', hours: rawHours, minutes };
    const hours = minutes >= 30 ? rawHours + 1 : rawHours;
    if (hours >= 24) return { kind: 'days', days: 1 };
    return { kind: 'hours', hours: Math.max(1, hours) };
  }
  // More than 24h always shows at least 2 days, matching the >24h warning boundary.
  return { kind: 'days', days: Math.max(1, Math.ceil(diff / 86_400_000)) };
}

export interface QuotaResetTexts {
  full: string | null;
  compact: string | null;
  short: string | null;
}

/** Builds full/compact/short countdown labels from one timestamp parse; invalid/expired returns nulls. */
export function formatQuotaReset(iso?: string | null, now = Date.now()): QuotaResetTexts {
  const diff = resetRemainingMs(iso, now);
  if (diff === null) return { full: null, compact: null, short: null };
  const reset = resetCountdown(diff);
  switch (reset.kind) {
    case 'minutes': {
      const text = t('quota.resetMinutes', { count: reset.minutes });
      return { full: text, compact: text, short: t('quota.minutes', { count: reset.minutes }) };
    }
    case 'hours': {
      const text = t('quota.resetHours', { count: reset.hours });
      return { full: text, compact: text, short: t('quota.hours', { count: reset.hours }) };
    }
    case 'mixed': {
      const roundedHours = Math.max(1, Math.round(reset.hours + reset.minutes / 60));
      return {
        full: t('quota.resetMixed', { hours: reset.hours, minutes: reset.minutes }),
        compact: t('quota.resetHours', { count: roundedHours }),
        short: t('quota.hours', { count: roundedHours }),
      };
    }
    case 'days': {
      const text = t('quota.resetDays', { count: reset.days });
      return { full: text, compact: text, short: t('quota.days', { count: reset.days }) };
    }
  }
}

/** Legacy reset text used by the Settings usage page; keep its original rounding/display behavior. */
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
