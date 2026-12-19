import { t } from './i18n';
import type { AccentKey } from '../types';

export interface AccentTokens {
  key: AccentKey;
  label: string;
  /** Soft tile background (avatars, icon tiles) */
  bg: string;
  /** Ink on the soft tile */
  fg: string;
  /** Saturated dot / bar */
  solid: string;
  /** Faint tinted surface */
  tint: string;
  border: string;
}

export const ACCENTS: Record<AccentKey, AccentTokens> = {
  lime: {
    key: 'lime',
    get label() { return t('color.lime'); },
    bg: '#DDF58B',
    fg: '#20301A',
    solid: '#9CCB2F',
    tint: '#F3F9DF',
    border: '#DCEBB3',
  },
  coral: {
    key: 'coral',
    get label() { return t('color.coral'); },
    bg: '#FFD8C4',
    fg: '#6E2F18',
    solid: '#EE8455',
    tint: '#FFF1E9',
    border: '#F7D4C1',
  },
  sky: {
    key: 'sky',
    get label() { return t('color.sky'); },
    bg: '#CFE4FF',
    fg: '#1C3D66',
    solid: '#5B9BE6',
    tint: '#EDF4FF',
    border: '#CFE0F6',
  },
  violet: {
    key: 'violet',
    get label() { return t('color.violet'); },
    bg: '#E2D7FF',
    fg: '#3D2A73',
    solid: '#8B72DD',
    tint: '#F4F0FF',
    border: '#DDD3F4',
  },
  amber: {
    key: 'amber',
    get label() { return t('color.amber'); },
    bg: '#FFE8A8',
    fg: '#5D4107',
    solid: '#E4AE3A',
    tint: '#FFF8E6',
    border: '#F1DFB1',
  },
  rose: {
    key: 'rose',
    get label() { return t('color.rose'); },
    bg: '#FFD4DE',
    fg: '#6D2438',
    solid: '#E47C97',
    tint: '#FFF1F4',
    border: '#F6D2DB',
  },
  teal: {
    key: 'teal',
    get label() { return t('color.teal'); },
    bg: '#C4F0E8',
    fg: '#13473F',
    solid: '#43B5A2',
    tint: '#EBF9F6',
    border: '#C5E8E1',
  },
  ink: {
    key: 'ink',
    get label() { return t('color.ink'); },
    bg: '#2A3A31',
    fg: '#EAF6C8',
    solid: '#5C7466',
    tint: '#EEF1EE',
    border: '#D5DDD7',
  },
};

export const ACCENT_KEYS: AccentKey[] = ['lime', 'coral', 'sky', 'violet', 'amber', 'rose', 'teal', 'ink'];

export function accent(key?: AccentKey | string | null): AccentTokens {
  return ACCENTS[(key as AccentKey) || 'lime'] ?? ACCENTS.lime;
}

export const BOT_EMOJIS = ['🧭', '🛠️', '🧪', '✍️', '📊', '🪄', '🧩', '🛰️', '🌱', '🦉', '🐝', '⚡'];
