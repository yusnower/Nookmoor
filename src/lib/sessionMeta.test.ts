import { describe, expect, it } from 'vitest';
import type { SessionMeta } from '../types';
import { CLAUDE_META, CODEX_META, DEMO_META } from './mock/seed';
import {
  applyOverridesToMeta,
  getModelChoices,
  getModelName,
  getWeightChoices,
  getWeightName,
  isProfileCatalogStale,
  metaHasModelChoices,
} from './sessionMeta';

describe('session meta model helpers', () => {
  it('extracts model choices from ACP config options, including grouped options', () => {
    const meta: SessionMeta = {
      configOptions: [
        {
          id: 'model',
          name: '模型',
          category: 'model',
          type: 'select',
          currentValue: 'b',
          options: [
            { group: 'Fast', name: 'Fast', options: [{ value: 'a', name: 'Model A' }] },
            { group: 'Pro', name: 'Pro', options: [{ value: 'b', name: 'Model B' }] },
          ],
        },
        { id: 'mode', name: '模式', category: 'mode', type: 'select', currentValue: 'auto', options: [{ value: 'auto', name: '自动' }] },
      ],
    };
    expect(getModelChoices(meta)).toEqual({
      current: 'b',
      options: [
        { id: 'a', name: 'Model A', description: undefined },
        { id: 'b', name: 'Model B', description: undefined },
      ],
    });
    expect(getModelName(meta, 'a')).toBe('Model A');
    expect(metaHasModelChoices(meta)).toBe(true);
  });

  it('falls back to legacy models metadata when configOptions are absent', () => {
    const meta: SessionMeta = {
      models: {
        currentModelId: 'm1',
        availableModels: [{ modelId: 'm1', name: 'Model One' }],
      },
    };
    expect(getModelChoices(meta)).toEqual({
      current: 'm1',
      options: [{ id: 'm1', name: 'Model One', description: undefined }],
    });
  });

  it('extracts model weight choices from thought_level/effort/reasoning_effort options', () => {
    const meta: SessionMeta = {
      configOptions: [
        {
          id: 'reasoning_effort',
          name: 'Reasoning effort',
          category: 'thought_level',
          type: 'select',
          currentValue: 'xhigh',
          options: [
            { value: 'low', name: 'Low' },
            { value: 'xhigh', name: 'Xhigh' },
            { value: 'max', name: 'Max' },
          ],
        },
        { id: 'mode', name: 'Mode', category: 'mode', type: 'select', currentValue: 'auto', options: [{ value: 'auto', name: 'Auto' }] },
        { id: 'ultracode', name: 'Ultracode', category: 'model_config', type: 'select', currentValue: 'off', options: [{ value: 'off', name: 'Off' }] },
      ],
    };
    expect(getWeightChoices(meta)).toEqual({
      id: 'reasoning_effort',
      name: 'Reasoning effort',
      current: 'xhigh',
      options: [
        { id: 'low', name: 'Low', description: undefined },
        { id: 'xhigh', name: 'Xhigh', description: undefined },
        { id: 'max', name: 'Max', description: undefined },
      ],
    });
    expect(getWeightName(meta, 'xhigh')).toBe('Xhigh');
    expect(getWeightChoices(CODEX_META)?.id).toBe('reasoning_effort');
    expect(getWeightChoices(CLAUDE_META)?.id).toBe('effort');
  });

  it('ignores agents without a weight option', () => {
    const meta: SessionMeta = {
      configOptions: [
        { id: 'model', name: '模型', category: 'model', type: 'select', currentValue: 'm', options: [{ value: 'm', name: 'M' }] },
        { id: 'mode', name: '模式', category: 'mode', type: 'select', currentValue: 'auto', options: [{ value: 'auto', name: '自动' }] },
      ],
    };
    expect(getWeightChoices(meta)).toBeNull();
    expect(getWeightName(meta, 'auto')).toBeNull();
  });

  it('treats missing or older-than-24h profile catalogs as stale', () => {
    const now = Date.parse('2026-12-17T12:00:00.000Z');
    expect(isProfileCatalogStale({ cachedMeta: null, cachedMetaUpdatedAt: null }, now)).toBe(true);
    expect(isProfileCatalogStale({ cachedMeta: DEMO_META, cachedMetaUpdatedAt: null }, now)).toBe(true);
    expect(
      isProfileCatalogStale({ cachedMeta: DEMO_META, cachedMetaUpdatedAt: '2026-12-16T11:59:00.000Z' }, now),
    ).toBe(true);
    expect(
      isProfileCatalogStale({ cachedMeta: DEMO_META, cachedMetaUpdatedAt: '2026-12-17T01:00:00.000Z' }, now),
    ).toBe(false);
  });

  it('merges explicit model overrides into meta for new chats', () => {
    const next = applyOverridesToMeta(CODEX_META, { model: 'gpt-5-codex-mini' });
    expect(next.configValues?.model).toBe('gpt-5-codex-mini');
    expect(next.configOptions?.find((o) => o.id === 'model')?.currentValue).toBe('gpt-5-codex-mini');
    expect(getModelChoices(next).current).toBe('gpt-5-codex-mini');
    expect(DEMO_META.configValues?.model).toBe('demo-2.5');
  });
});
