import type { AgentProfile } from '../types';

export const DEFAULT_MAX_CONCURRENT = 5;

/** Keeps the per-agent turn concurrency setting within 1..64, defaulting to 5. */
export function profileMaxConcurrent(profile?: Pick<AgentProfile, 'maxConcurrent'> | null): number {
  const value = profile?.maxConcurrent;
  if (typeof value !== 'number' || !Number.isFinite(value) || value <= 0) return DEFAULT_MAX_CONCURRENT;
  return Math.min(64, Math.max(1, Math.round(value)));
}
