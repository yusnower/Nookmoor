import { t } from './i18n';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useCallback } from 'react';
import type { AgentProfile, AppData, Bot, Task, TaskStatus } from '../types';
import { bridge } from './bridge';
import { DEFAULT_MAX_CONCURRENT, profileMaxConcurrent } from './concurrency';

export { DEFAULT_MAX_CONCURRENT, profileMaxConcurrent };

export const APP_QUERY_KEY = ['nookmoor', 'app-data'] as const;

export function useAppData() {
  return useQuery({
    queryKey: APP_QUERY_KEY,
    queryFn: () => bridge.loadApp(),
    staleTime: Infinity,
    gcTime: Infinity,
  });
}

export function useSetAppData() {
  const queryClient = useQueryClient();
  return useCallback(
    (data: AppData) => {
      queryClient.setQueryData(APP_QUERY_KEY, data);
    },
    [queryClient],
  );
}

export function pickProfile(data: AppData | undefined, id?: string | null): AgentProfile | undefined {
  if (!data) return undefined;
  const profiles = data.profiles;
  const anyEnabled = profiles.some((p) => p.enabled);
  const usable = (p: AgentProfile) => !anyEnabled || p.enabled;
  return (
    profiles.find((p) => p.id === id && usable(p)) ??
    profiles.find((p) => p.id === data.settings.defaultModelId && usable(p)) ??
    profiles.find((p) => usable(p)) ??
    profiles[0]
  );
}

export function enabledProfiles(data: AppData | undefined): AgentProfile[] {
  if (!data) return [];
  const enabled = data.profiles.filter((p) => p.enabled);
  return enabled.length ? enabled : data.profiles;
}

export function findBot(data: AppData | undefined, id?: string | null): Bot | undefined {
  if (!data) return undefined;
  return data.bots.find((b) => b.id === id);
}

export function findTask(data: AppData | undefined, id?: string | null): Task | undefined {
  if (!data) return undefined;
  return data.tasks.find((t) => t.id === id);
}

export const TASK_STATUS_LABEL: Record<TaskStatus, string> = {
  get queued() { return t('status.queued'); },
  get running() { return t('status.executing'); },
  get waiting_approval() { return t('status.approval'); },
  get review() { return t('status.review'); },
  get done() { return t('status.done'); },
  get error() { return t('status.error'); },
  get cancelled() { return t('status.cancelled'); },
};
