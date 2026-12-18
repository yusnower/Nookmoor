import type {
  AgentProfile,
  ConfigOption,
  ConfigSelectGroup,
  ConfigSelectOption,
  SessionMeta,
} from '../types';

export interface ModelChoice {
  id: string;
  name: string;
  description?: string | null;
}

export interface WeightChoices {
  /** ACP config option id used for session/set_config_option (e.g. effort / reasoning_effort / thought_level). */
  id: string;
  name: string;
  current: string | null;
  options: ModelChoice[];
}

export const PROFILE_CATALOG_TTL_MS = 24 * 60 * 60 * 1000;

export function flattenConfigOptions(
  options?: Array<ConfigSelectOption | ConfigSelectGroup>,
): ConfigSelectOption[] {
  const flat: ConfigSelectOption[] = [];
  for (const entry of options ?? []) {
    if ('group' in entry) flat.push(...entry.options);
    else flat.push(entry);
  }
  return flat;
}

function isModelOption(option: ConfigOption): boolean {
  return option.category === 'model' || option.id === 'model';
}

function isWeightOption(option: ConfigOption): boolean {
  if (option.type !== 'select') return false;
  if (option.category === 'thought_level') return true;
  if (option.category === 'mode' || option.category === 'model') return false;
  const id = option.id.toLowerCase();
  return (
    id === 'effort' ||
    id === 'thought_level' ||
    id === 'thoughtlevel' ||
    id === 'reasoning_effort' ||
    id === 'reasoning'
  );
}

/** Picks the model selector out of an ACP session meta (configOptions first, legacy models fallback). */
export function getModelChoices(meta?: SessionMeta | null): { current: string | null; options: ModelChoice[] } {
  if (!meta) return { current: null, options: [] };
  const modelOption = (meta.configOptions ?? []).find(isModelOption);
  if (modelOption && modelOption.type === 'select') {
    const options = flattenConfigOptions(modelOption.options).map((o) => ({
      id: o.value,
      name: o.name,
      description: o.description,
    }));
    return { current: String(modelOption.currentValue), options };
  }
  if (meta.models?.availableModels?.length) {
    return {
      current: meta.models.currentModelId,
      options: meta.models.availableModels.map((m) => ({
        id: m.modelId,
        name: m.name,
        description: m.description,
      })),
    };
  }
  return { current: null, options: [] };
}

export function getModelName(meta: SessionMeta | null | undefined, modelId?: string | null): string | null {
  const { current, options } = getModelChoices(meta);
  const wanted = modelId ?? current;
  if (!wanted) return null;
  return options.find((o) => o.id === wanted)?.name ?? wanted;
}

export function metaHasModelChoices(meta?: SessionMeta | null): boolean {
  return getModelChoices(meta).options.length > 0;
}

export function weightOptionLabel(choice: { id: string; name?: string | null }): string {
  return choice.name || choice.id;
}

/** Picks the model weight / reasoning-effort selector out of ACP configOptions. */
export function getWeightChoices(meta?: SessionMeta | null): WeightChoices | null {
  if (!meta) return null;
  const option = (meta.configOptions ?? []).find(isWeightOption);
  if (!option || option.type !== 'select') return null;
  const options = flattenConfigOptions(option.options).map((o) => ({
    id: o.value,
    name: weightOptionLabel({ id: o.value, name: o.name }),
    description: o.description,
  }));
  if (options.length === 0) return null;
  return {
    id: option.id,
    name: option.name,
    current: String(option.currentValue),
    options,
  };
}

export function getWeightName(meta: SessionMeta | null | undefined, weightId?: string | null): string | null {
  const choices = getWeightChoices(meta);
  if (!choices) return null;
  const wanted = weightId ?? choices.current;
  if (!wanted) return null;
  return choices.options.find((o) => o.id === wanted)?.name ?? weightOptionLabel({ id: wanted });
}

/** Daily catalog freshness check: refresh agent models/weights when missing or older than 24h. */
export function isProfileCatalogStale(
  profile: Pick<AgentProfile, 'cachedMeta' | 'cachedMetaUpdatedAt'>,
  now = Date.now(),
): boolean {
  if (!metaHasModelChoices(profile.cachedMeta)) return true;
  const updatedAt = profile.cachedMetaUpdatedAt ? Date.parse(profile.cachedMetaUpdatedAt) : Number.NaN;
  if (!Number.isFinite(updatedAt)) return true;
  return now - updatedAt >= PROFILE_CATALOG_TTL_MS;
}

/** Merges explicit config choices into persisted meta (used by the browser preview engine). */
export function applyOverridesToMeta(meta: SessionMeta | null | undefined, overrides?: Record<string, string | boolean>): SessionMeta {
  const next: SessionMeta = {
    ...(meta ?? {}),
    configValues: { ...(meta?.configValues ?? {}) },
  };
  if (!overrides) return next;
  for (const [key, value] of Object.entries(overrides)) {
    next.configValues = { ...(next.configValues ?? {}), [key]: value };
  }
  if (next.configOptions) {
    next.configOptions = next.configOptions.map((option) =>
      option.id in overrides ? { ...option, currentValue: overrides[option.id] } : option,
    );
  }
  return next;
}
