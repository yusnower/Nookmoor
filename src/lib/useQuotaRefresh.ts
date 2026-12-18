import { useEffect, useRef } from 'react';
import type { ProfileQuota } from '../types';
import { bridge } from './bridge';
import { useSetAppData } from './appData';

const QUOTA_TTL_MS = 5 * 60 * 1000;
const FAILURE_COOLDOWN_MS = 2 * 60 * 1000;
const RECHECK_MS = 60 * 1000;

const inFlight = new Set<string>();
const failedAt = new Map<string, number>();

export function isQuotaStale(quota: ProfileQuota | undefined | null, now = Date.now()): boolean {
  if (!quota) return true;
  const updated = Date.parse(quota.updatedAt);
  if (!Number.isFinite(updated)) return true;
  return now - updated >= QUOTA_TTL_MS;
}

/**
 * Keeps account quota for the selected agent reasonably fresh so the composer can show a
 * compact quota bar. Failures are throttled and silently ignored (no bar is rendered).
 */
export function useQuotaRefresh(profileId: string | undefined, quotas?: Record<string, ProfileQuota>) {
  const setAppData = useSetAppData();
  const quotasRef = useRef(quotas);
  quotasRef.current = quotas;

  useEffect(() => {
    if (!profileId) return;
    const check = () => {
      const current = quotasRef.current?.[profileId];
      if (current && !isQuotaStale(current)) return;
      const failed = failedAt.get(profileId);
      if (failed && Date.now() - failed < FAILURE_COOLDOWN_MS) return;
      if (inFlight.has(profileId)) return;
      inFlight.add(profileId);
      void bridge
        .refreshProfileQuota(profileId)
        .then((next) => {
          failedAt.delete(profileId);
          setAppData(next);
        })
        .catch(() => {
          failedAt.set(profileId, Date.now());
        })
        .finally(() => {
          inFlight.delete(profileId);
        });
    };
    check();
    const timer = window.setInterval(check, RECHECK_MS);
    return () => window.clearInterval(timer);
  }, [profileId, setAppData]);
}
