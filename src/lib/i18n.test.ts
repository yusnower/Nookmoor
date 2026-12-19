import { describe, expect, it } from 'vitest';
import { catalogs, errorMessage, isLocale, LOCALE_LABELS, LOCALES, resolveLocale, translate, type MessageId } from './i18n';

describe('language selection', () => {
  it.each([
    [['en-GB'], 'en'],
    [['zh-Hans-HK'], 'zh-CN'],
    [['zh-Hant-CN'], 'zh-TW'],
    [['zh-HK'], 'zh-TW'],
    [['zh-MO'], 'zh-TW'],
    [['zh-TW'], 'zh-TW'],
    [['zh-SG'], 'zh-CN'],
    [['zh'], 'zh-CN'],
    [['pt-PT'], 'pt-BR'],
    [['it-IT', 'de-AT'], 'de'],
    [['invalid tag', 'es-MX'], 'es'],
    [['fr-CA', 'ja-JP'], 'fr'],
    [['ko-KR'], 'ko'],
    [['ja'], 'ja'],
    [['it', 'ru'], 'en'],
    [[], 'en'],
  ] as const)('matches %j to %s', (tags, expected) => {
    expect(resolveLocale(tags)).toBe(expected);
  });

  it('does not accept inherited object keys or unknown preferences', () => {
    expect(isLocale('constructor')).toBe(false);
    expect(isLocale('zh-HK')).toBe(false);
    expect(isLocale('zh-TW')).toBe(true);
    expect(isLocale(null)).toBe(false);
  });
});

describe('translations', () => {
  it('reorders arguments without interpreting user text as a template', () => {
    const values = { count: 2, name: 'Demo {path} $&', path: '~/project' };
    expect(translate('en', 'bot.deleteWarning', values)).toContain('(2) for Demo {path} $&');
    expect(translate('zh-CN', 'bot.deleteWarning', values)).toContain('Demo {path} $& 关联的 2 个');
    expect(translate('en', 'usage.totals', { tokens: '31k', count: 1234 })).toContain('1,234');
    expect(errorMessage('路径不存在：/tmp/demo')).toBe('Path not found: /tmp/demo');
    expect(errorMessage('external agent output')).toBe('external agent output');
  });

  it.each(LOCALES)('has every message and the same interpolation fields in %s', (locale) => {
    const signature = (text: string) => text.match(/\{\w+\}/g)?.sort() ?? [];
    const ids = Object.keys(catalogs.en) as MessageId[];
    const catalog = catalogs[locale];
    expect(LOCALE_LABELS[locale]).toBeTruthy();
    expect(Object.keys(catalog).sort()).toEqual([...ids].sort());
    for (const id of ids) {
      const text = catalog[id]!;
      expect(typeof text, id).toBe('string');
      expect(text.trim(), id).not.toBe('');
      expect(signature(text), id).toEqual(signature(catalogs.en[id]!));
      expect(text.replace(/\{\w+\}/g, ''), id).not.toMatch(/[{}]/);
    }
  });
});
