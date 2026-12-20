import { createContext, Fragment, useCallback, useContext, useEffect, useLayoutEffect, useState, type ReactNode } from 'react';
import en from './locales/en.json';
import zhCN from './locales/zh-CN.json';
import zhTW from './locales/zh-TW.json';
import ja from './locales/ja.json';
import ko from './locales/ko.json';
import de from './locales/de.json';
import fr from './locales/fr.json';
import es from './locales/es.json';
import ptBR from './locales/pt-BR.json';

export const LOCALE_STORAGE_KEY = 'nookmoor.locale';
export const LOCALES = ['en', 'zh-CN', 'zh-TW', 'ja', 'ko', 'de', 'fr', 'es', 'pt-BR'] as const;
export type Locale = (typeof LOCALES)[number];
export type MessageId = keyof typeof en;
export const LOCALE_LABELS: Record<Locale, string> = {
  en: 'English',
  'zh-CN': '简体中文',
  'zh-TW': '繁體中文',
  ja: '日本語',
  ko: '한국어',
  de: 'Deutsch',
  fr: 'Français',
  es: 'Español',
  'pt-BR': 'Português (BR)',
};

export const catalogs: Record<Locale, Partial<Record<MessageId, string>>> = {
  en, 'zh-CN': zhCN, 'zh-TW': zhTW, ja, ko, de, fr, es, 'pt-BR': ptBR,
};

// Parameter names are shared by all catalogs, even when their word order differs.
interface ParametersByMessage {
  'link.open': 'url';
  'file.open': 'path';
  'file.system': 'path';
  'botChat.heading': 'name';
  'botChat.intro': 'role' | 'name' | 'path';
  'botChat.placeholder': 'name';
  'bot.ready': 'name';
  'bot.projectLinked': 'project';
  'common.editNamed': 'name';
  'bot.entries': 'count';
  'model.disabledName': 'name';
  'bot.clearQuestion': 'name';
  'bot.startAgain': 'name';
  'common.deleteNamed': 'name';
  'bot.deleteWarning': 'count' | 'name' | 'path';
  'common.deletedNamed': 'name';
  'bot.projectFolder': 'path';
  'task.deleteWarning': 'title';
  'task.stopWarning': 'title';
  'task.first': 'name';
  'task.firstHint': 'name';
  'task.spawned': 'count';
  'task.runningCount': 'count';
  'task.moreRunning': 'count';
  'task.placeholder': 'name';
  'log.errorDetail': 'error';
  'log.addMessage': 'name';
  'log.runningCount': 'count';
  'log.childCount': 'count';
  'task.followUp': 'name';
  'permission.denied': 'option';
  'permission.allowed': 'option';
  'activity.stepsCount': 'count';
  'activity.permissionsCount': 'count';
  'attachment.remove': 'name';
  'picker.loading': 'name';
  'picker.effortFor': 'name';
  'picker.use': 'name';
  'quota.used': 'label' | 'percent';
  'quota.remainingAria': 'label' | 'percent';
  'nav.used': 'percent';
  'model.added': 'name';
  'model.proxyHint': 'variables';
  'quota.hours': 'count';
  'quota.minutes': 'count';
  'quota.days': 'count';
  'quota.remaining': 'amount' | 'unit';
  'quota.limit': 'amount' | 'unit';
  'quota.resetMinutes': 'count';
  'quota.resetMixed': 'hours' | 'minutes';
  'quota.resetHours': 'count';
  'quota.resetDays': 'count';
  'usage.totals': 'tokens' | 'count';
  'notification.review': 'name';
  'notification.reviewTitle': 'title';
  'attachment.max': 'count';
  'welcome.heading': 'bot';
  'chat.deleteWarning': 'title';
  'chat.messageCount': 'count';
  'settings.deleteQuestion': 'name';
  'settings.modelCount': 'count';
  'settings.envCount': 'count';
  'settings.enable': 'name';
  'settings.limitFor': 'name';
  'settings.raiseLimit': 'name';
  'settings.lowerLimit': 'name';
  'settings.updated': 'time';
  'settings.quotaHint': 'status' | 'usage';
  'settings.shortcuts': 'shortcut';
  'botChat.eyebrow': 'project';
  'error.pathMissing': 'path';
  'error.projectMissing': 'path';
  'error.projectFolder': 'path';
  'error.launchFailed': 'detail';
  'error.commandMissing': 'command';
  'error.openFailed': 'detail';
  'error.urlFailed': 'detail';
  'error.sessionFailed': 'detail';
  'error.handshake': 'detail';
  'error.session': 'detail';
}
type WithValues = keyof ParametersByMessage;
type Values = Record<string, string | number>;
type Args<Id extends MessageId> = Id extends WithValues
  ? [values: Record<ParametersByMessage[Id], string | number>]
  : [];

export function isLocale(value: unknown): value is Locale {
  return typeof value === 'string' && Object.hasOwn(catalogs, value);
}

export function resolveLocale(languages: readonly string[]): Locale {
  for (const tag of languages) {
    try {
      const { language, script, region } = new Intl.Locale(tag);
      if (language === 'zh') {
        if (script === 'Hans') return 'zh-CN';
        if (script === 'Hant' || region === 'TW' || region === 'HK' || region === 'MO') return 'zh-TW';
        return 'zh-CN';
      }
      if (language === 'pt') return 'pt-BR';
      if (isLocale(language)) return language;
    } catch {
      // A malformed preference shouldn't hide the next valid language.
    }
  }
  return 'en';
}

function systemLocale(): Locale {
  if (typeof navigator === 'undefined') return 'en';
  return resolveLocale(navigator.languages?.length ? navigator.languages : [navigator.language]);
}

export function detectPreference(): Locale | null {
  try {
    const stored = localStorage.getItem(LOCALE_STORAGE_KEY);
    return isLocale(stored) ? stored : null;
  } catch {
    return null;
  }
}

const initialPreference = typeof window === 'undefined' ? null : detectPreference();
let currentLocale: Locale = initialPreference ?? (typeof document === 'undefined' ? 'en' : systemLocale());

export function getLocale(): Locale {
  return currentLocale;
}

export function formatNumber(value: number, options?: Intl.NumberFormatOptions): string {
  return value.toLocaleString(currentLocale, options);
}

export function formatPercent(value: number, maximumFractionDigits = 0): string {
  return formatNumber(value / 100, { style: 'percent', maximumFractionDigits });
}

export function translate<Id extends MessageId>(locale: Locale, id: Id, ...args: Args<Id>): string {
  const template = catalogs[locale][id] || en[id];
  const values: Values | undefined = args[0];
  if (!values) return template;
  return template.replace(/\{(\w+)\}/g, (token, name: string) => {
    if (!Object.hasOwn(values, name)) return token;
    const value = values[name];
    return typeof value === 'number' ? value.toLocaleString(locale) : value;
  });
}

// Also used by notifications, native file pickers and other non-React utilities.
export function t<Id extends MessageId>(id: Id, ...args: Args<Id>): string {
  return translate(currentLocale, id, ...args);
}

type LanguagePreference = Locale | null;
const LanguageContext = createContext({
  locale: currentLocale,
  followSystem: !initialPreference,
  setLocale: (_preference: LanguagePreference) => {},
  t,
});

export function I18nProvider({ children }: { children: ReactNode }) {
  const [state, setState] = useState({ locale: currentLocale, followSystem: !initialPreference });
  const apply = useCallback((preference: LanguagePreference) => {
    currentLocale = preference ?? systemLocale();
    setState({ locale: currentLocale, followSystem: preference === null });
  }, []);

  const setLocale = useCallback((preference: LanguagePreference) => {
    try {
      if (preference) localStorage.setItem(LOCALE_STORAGE_KEY, preference);
      else localStorage.removeItem(LOCALE_STORAGE_KEY);
    } catch {
      // The selection remains available for the current session without storage.
    }
    apply(preference);
  }, [apply]);

  useLayoutEffect(() => {
    document.documentElement.lang = state.locale;
  }, [state.locale]);

  useEffect(() => {
    const onSystemChange = () => {
      if (state.followSystem) apply(null);
    };
    const onStorage = (event: StorageEvent) => {
      if (event.key === LOCALE_STORAGE_KEY || event.key === null) apply(detectPreference());
    };
    window.addEventListener('languagechange', onSystemChange);
    window.addEventListener('storage', onStorage);
    return () => {
      window.removeEventListener('languagechange', onSystemChange);
      window.removeEventListener('storage', onStorage);
    };
  }, [apply, state.followSystem]);

  return <LanguageContext.Provider value={{ ...state, setLocale, t }}>{children}</LanguageContext.Provider>;
}

export function useI18n() {
  return useContext(LanguageContext);
}

export function Trans<Id extends WithValues>({ id, values }: {
  id: Id;
  values: Record<ParametersByMessage[Id], ReactNode>;
}) {
  const { locale } = useI18n();
  const parts: Record<string, ReactNode> = values;
  return (catalogs[locale][id] || en[id]).split(/(\{\w+\})/g).map((part, index) => (
    <Fragment key={index}>{index % 2 ? parts[part.slice(1, -1)] : part}</Fragment>
  ));
}

// Existing profiles and task records are stored verbatim. Only localize known
// built-in labels at display time, never arbitrary project or agent content.
type PlainId = Exclude<MessageId, WithValues>;

function knownLabel(value: string, ids: readonly PlainId[]): string {
  const id = ids.find((key) => zhCN[key] === value);
  return id ? t(id) : value;
}

export function defaultRole(bot: { id: string; role: string }): string {
  const defaults: Record<string, PlainId> = {
    bot_atlas: 'bot.researchRole', bot_forge: 'bot.devRole', bot_muse: 'bot.designRole',
  };
  const key = defaults[bot.id];
  return key && zhCN[key] === bot.role ? t(key) : bot.role;
}

const presetDescriptions: PlainId[] = [
  'preset.opencode', 'preset.codex', 'preset.codexShort', 'preset.claude', 'preset.gemini',
  'preset.kimi', 'preset.minimax', 'preset.antigravity', 'preset.qwen', 'preset.goose',
];

export function profileDescription(value: string): string {
  return knownLabel(value, presetDescriptions);
}

export function previewDescription(value: string): string {
  return knownLabel(value, [
    'picker.balanced', 'picker.deep', 'picker.fast', 'picker.defaultCode', 'picker.quickCode',
    'picker.general', 'picker.codeTools', 'picker.refactor', 'picker.simple', 'picker.complex',
    'picker.response', 'picker.frequent', 'picker.long', 'picker.highThroughput', 'picker.light',
    'picker.highspeed', 'picker.quick', 'picker.latest', 'picker.thinking', 'picker.longTask',
  ]);
}

export function permissionLabel(value: string): string {
  return knownLabel(value, ['permission.allowOnce', 'permission.allowSession', 'permission.reject', 'permission.rejectOnce']);
}

export function meterLabel(value: string): string {
  return knownLabel(value, ['quota.weekLimit', 'quota.hourLimit', 'quota.monthLimit']);
}

const namedErrors: PlainId[] = [
  'error.interrupted', 'error.botName', 'error.botProject', 'error.modelName', 'error.agentCommand',
  'error.lastModel', 'error.emptyCommand', 'error.noModel', 'error.noQuota', 'error.noChat',
  'error.noMessage', 'error.noBot', 'error.noTaskPrompt', 'error.noTask', 'preview.noImage', 'error.image',
  'error.acpClosed', 'error.unsupportedLink', 'error.unknownAgent', 'error.noNode', 'error.noCodex',
];

// Only translate errors emitted by the application itself. Keep raw provider
// diagnostics, tool output and unknown error details intact.
export function errorMessage(error: unknown): string {
  const text = error instanceof Error ? error.message : String(error);
  const details = [
    'error.launchFailed', 'error.openFailed', 'error.urlFailed', 'error.sessionFailed',
    'error.handshake', 'error.session',
  ] as const;
  for (const id of details) {
    const prefix = zhCN[id].split('{')[0];
    if (text.startsWith(prefix)) return t(id, { detail: text.slice(prefix.length) });
  }
  for (const id of ['error.pathMissing', 'error.projectMissing', 'error.projectFolder'] as const) {
    const prefix = zhCN[id].split('{')[0];
    if (text.startsWith(prefix)) return t(id, { path: text.slice(prefix.length) });
  }
  const [start, end] = zhCN['error.commandMissing'].split('{command}');
  if (text.startsWith(start) && text.endsWith(end)) return t('error.commandMissing', { command: text.slice(start.length, -end.length) });
  return knownLabel(text, namedErrors);
}
