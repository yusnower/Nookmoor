import { t, getLocale, formatNumber } from './i18n';
import clsx, { type ClassValue } from 'clsx';
import type { UsageInfo } from '../types';

export function cn(...inputs: ClassValue[]): string {
  return clsx(inputs);
}

export function nowIso(): string {
  return new Date().toISOString();
}

export function newId(prefix = ''): string {
  const raw = typeof crypto.randomUUID === 'function'
    ? crypto.randomUUID()
    : Array.from(crypto.getRandomValues(new Uint8Array(16)), (byte) => byte.toString(16).padStart(2, '0')).join('');
  return prefix ? `${prefix}_${raw}` : raw;
}

export function projectNameFromPath(path: string): string {
  const normalized = path.replace(/\\/g, '/').replace(/\/+$/, '');
  const parts = normalized.split('/').filter(Boolean);
  return parts[parts.length - 1] || 'project';
}

export function shortenPath(path: string): string {
  if (!path) return '';
  return path
    .replace(/^\/Users\/[^/]+/, '~')
    .replace(/^\/home\/[^/]+/, '~')
    .replace(/^\/private\/var\/folders\/[^/]+\/[^/]+\/T\//, 'tmp/');
}

export function formatRelativeTime(iso?: string | null): string {
  if (!iso) return '';
  const date = new Date(iso);
  const diff = date.getTime() - Date.now();
  if (!Number.isFinite(diff)) return '';
  const abs = Math.abs(diff);
  if (abs < 45_000) return diff > 0 ? t('time.soon') : t('time.now');
  const intl = new Intl.RelativeTimeFormat(getLocale(), { numeric: 'auto' });
  const minutes = Math.round(abs / 60_000);
  if (minutes < 60) return intl.format(Math.sign(diff) * minutes, 'minute');
  const hours = Math.round(abs / 3_600_000);
  if (hours < 24) return intl.format(Math.sign(diff) * hours, 'hour');
  const days = Math.round(abs / 86_400_000);
  if (days < 7) return intl.format(Math.sign(diff) * days, 'day');
  return date.toLocaleDateString(getLocale(), {
    year: date.getFullYear() === new Date().getFullYear() ? undefined : 'numeric',
    month: 'short',
    day: 'numeric',
  });
}

export function formatClock(iso?: string | null): string {
  const date = new Date(iso ?? '');
  if (!Number.isFinite(date.getTime())) return '';
  return date.toLocaleTimeString(getLocale(), { hour: '2-digit', minute: '2-digit' });
}

export function formatDateTime(iso?: string | null): string {
  const date = new Date(iso ?? '');
  if (!Number.isFinite(date.getTime())) return '—';
  return date.toLocaleString(getLocale(), { dateStyle: 'medium', timeStyle: 'short' });
}

export function formatFullDateTime(iso?: string | null): string {
  const date = new Date(iso ?? '');
  if (!Number.isFinite(date.getTime())) return '—';
  return date.toLocaleString(getLocale(), {
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
    hour12: false,
  });
}

export function decimal(value: number, digits: number): string {
  return formatNumber(value, { minimumFractionDigits: digits, maximumFractionDigits: digits });
}

export function formatDuration(ms?: number | null): string {
  if (ms == null || Number.isNaN(ms)) return '';
  if (ms < 1000) return `${Math.max(1, Math.round(ms))}ms`;
  const seconds = ms / 1000;
  if (seconds < 60) return `${seconds < 10 ? decimal(seconds, 1) : Math.round(seconds)}s`;
  const mins = Math.floor(seconds / 60);
  const rest = Math.round(seconds % 60);
  return `${mins}m ${rest}s`;
}

export function formatTokens(usage?: UsageInfo | null): string | null {
  if (!usage) return null;
  const total =
    usage.totalTokens ??
    (usage.inputTokens != null || usage.outputTokens != null
      ? (usage.inputTokens ?? 0) + (usage.outputTokens ?? 0)
      : null);
  if (total == null || Number.isNaN(total)) return null;
  if (total >= 1_000_000) return `${decimal(total / 1_000_000, 1)}M tokens`;
  if (total >= 1000) return `${decimal(total / 1000, total >= 10_000 ? 0 : 1)}k tokens`;
  return `${total} tokens`;
}

export function formatFileSize(bytes?: number | null): string {
  if (bytes == null) return '';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${decimal(bytes / 1024, bytes < 10 * 1024 ? 1 : 0)} KB`;
  return `${decimal(bytes / (1024 * 1024), 1)} MB`;
}

export function truncate(text: string, max: number): string {
  const clean = text.replace(/\s+/g, ' ').trim();
  if (clean.length <= max) return clean;
  return `${clean.slice(0, max).trimEnd()}…`;
}

export function makeTitle(prompt: string, fallback = t('nav.newChat')): string {
  const firstLine = prompt
    .split('\n')
    .map((line) => line.trim())
    .find(Boolean);
  if (!firstLine) return fallback;
  const cleaned = firstLine.replace(/^#+\s*/, '').replace(/[`*_>]/g, '');
  return truncate(cleaned, 26) || fallback;
}

export function stripMarkdown(md: string): string {
  return md
    .replace(/```[\s\S]*?```/g, t('code.placeholder'))
    .replace(/`([^`]+)`/g, '$1')
    .replace(/!\[[^\]]*]\([^)]*\)/g, '')
    .replace(/\[([^\]]+)]\([^)]*\)/g, '$1')
    .replace(/^#{1,6}\s+/gm, '')
    .replace(/^>\s?/gm, '')
    .replace(/[*_~]/g, '')
    .replace(/\s+/g, ' ')
    .trim();
}

export function isMacPlatform(): boolean {
  if (typeof navigator === 'undefined') return true;
  return /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);
}

export function clampNumber(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}
