import { useCallback, useEffect, useRef, useState } from 'react';
import type { AgentProfile, SessionMeta } from '../types';
import type { ConfigOverrides } from './bridgeTypes';
import type { StreamDraft } from './streamStore';
import { bridge } from './bridge';
import { useSetAppData } from './appData';
import {
  getModelChoices,
  getWeightChoices,
  isProfileCatalogStale,
} from './sessionMeta';

const globalPreparing = new Set<string>();
const CATALOG_RECHECK_MS = 60 * 60 * 1000;

export interface ModelPickerOptions {
  profiles: AgentProfile[];
  profileId: string;
  setProfileId: (id: string) => void;
  pendingModelId: string | null;
  setPendingModelId: (id: string | null) => void;
  pendingWeightId?: string | null;
  setPendingWeightId?: (id: string | null) => void;
  persistedMeta?: SessionMeta | null;
  persistedProfileId?: string | null;
  draft?: StreamDraft | null;
}

export function useModelPicker({
  profiles,
  profileId,
  setProfileId,
  pendingModelId,
  setPendingModelId,
  pendingWeightId = null,
  setPendingWeightId,
  persistedMeta,
  persistedProfileId,
  draft,
}: ModelPickerOptions) {
  const setAppData = useSetAppData();
  const [preparing, setPreparing] = useState<Record<string, boolean>>({});
  const mounted = useRef(true);
  const profilesRef = useRef(profiles);
  profilesRef.current = profiles;

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const profile = profiles.find((p) => p.id === profileId) ?? profiles[0];

  const prepare = useCallback(
    async (id: string) => {
      if (!id || globalPreparing.has(id)) return;
      globalPreparing.add(id);
      setPreparing((prev) => ({ ...prev, [id]: true }));
      try {
        const next = await bridge.prepareProfile(id);
        setAppData(next);
      } catch {
        // The agent CLI may be missing or slow; stale cached choices remain usable.
      } finally {
        globalPreparing.delete(id);
        if (mounted.current) {
          setPreparing((prev) => {
            const copy = { ...prev };
            delete copy[id];
            return copy;
          });
        }
      }
    },
    [setAppData],
  );

  const selectedProfileId = profile?.id ?? '';
  const selectedCatalogStale = !!profile && isProfileCatalogStale(profile);
  const selectedCatalogTimestamp = profile?.cachedMetaUpdatedAt ?? null;

  // Refresh missing or daily-stale model/weight catalogs (also re-checks hourly while the app stays open).
  useEffect(() => {
    if (!selectedProfileId) return;
    const check = () => {
      const current = profilesRef.current.find((p) => p.id === selectedProfileId);
      if (current && isProfileCatalogStale(current)) {
        void prepare(selectedProfileId);
      }
    };
    check();
    const timer = window.setInterval(check, CATALOG_RECHECK_MS);
    return () => window.clearInterval(timer);
  }, [selectedProfileId, selectedCatalogStale, selectedCatalogTimestamp, prepare]);

  const matchingMeta = persistedProfileId === profileId ? persistedMeta : null;
  const targetMeta: SessionMeta | null = draft?.meta ?? matchingMeta ?? profile?.cachedMeta ?? null;

  const metaCurrent = getModelChoices(targetMeta).current;
  const currentModelId = pendingModelId ?? metaCurrent;

  const weightChoices = getWeightChoices(targetMeta);
  const pendingWeightValid =
    !!weightChoices && !!pendingWeightId && weightChoices.options.some((o) => o.id === pendingWeightId);
  const currentWeightId = weightChoices ? (pendingWeightValid ? pendingWeightId : weightChoices.current) : null;

  const configOverrides: ConfigOverrides | undefined = (() => {
    const overrides: ConfigOverrides = {};
    if (currentModelId) overrides.model = currentModelId;
    if (weightChoices && pendingWeightValid && pendingWeightId) {
      overrides[weightChoices.id] = pendingWeightId;
    }
    return Object.keys(overrides).length > 0 ? overrides : undefined;
  })();

  const selectModel = useCallback(
    (nextProfileId: string, modelId?: string) => {
      const nextProfile = profiles.find((p) => p.id === nextProfileId) ?? profiles[0];
      const profileChanged = nextProfileId !== profileId;
      if (profileChanged) {
        setProfileId(nextProfileId);
        setPendingWeightId?.(null);
      }
      if (modelId !== undefined) {
        setPendingModelId(modelId);
      } else if (profileChanged) {
        setPendingModelId(null);
      }
      if (nextProfile && isProfileCatalogStale(nextProfile)) {
        void prepare(nextProfile.id);
      }
    },
    [profiles, profileId, prepare, setPendingModelId, setPendingWeightId, setProfileId],
  );

  const selectWeight = useCallback(
    (nextProfileId: string, weightId: string) => {
      const nextProfile = profiles.find((p) => p.id === nextProfileId) ?? profiles[0];
      const profileChanged = nextProfileId !== profileId;
      if (profileChanged) {
        setProfileId(nextProfileId);
        setPendingModelId(null);
      }
      setPendingWeightId?.(weightId);
      if (nextProfile && isProfileCatalogStale(nextProfile)) {
        void prepare(nextProfile.id);
      }
    },
    [profiles, profileId, prepare, setPendingModelId, setPendingWeightId, setProfileId],
  );

  return {
    profile,
    meta: targetMeta,
    currentModelId,
    currentWeightId,
    weightConfigId: weightChoices?.id ?? null,
    configOverrides,
    preparing,
    prepareProfile: prepare,
    selectModel,
    selectWeight,
  };
}
