import { describe, expect, it, vi } from 'vitest';
import {
  formatDuration,
  formatFileSize,
  formatFullDateTime,
  formatTokens,
  makeTitle,
  newId,
  projectNameFromPath,
  shortenPath,
  stripMarkdown,
  truncate,
} from './format';

describe('format helpers', () => {
  it('uses Web Crypto for IDs even when randomUUID is unavailable', () => {
    const getRandomValues = vi.fn(crypto.getRandomValues.bind(crypto));
    vi.stubGlobal('crypto', { getRandomValues });
    try {
      expect(newId('preview')).toMatch(/^preview_[a-f0-9]{32}$/);
      expect(getRandomValues).toHaveBeenCalledOnce();
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it('derives readable project names from unix and windows paths', () => {
    expect(projectNameFromPath('~/Nookmoor/atlas-research')).toBe('atlas-research');
    expect(projectNameFromPath('/Users/demo/Nookmoor/aurora-web/')).toBe('aurora-web');
    expect(projectNameFromPath('C:\\work\\demo\\')).toBe('demo');
    expect(projectNameFromPath('')).toBe('project');
  });

  it('shortens home directories for display', () => {
    expect(shortenPath('/Users/demo/Nookmoor/atlas-research')).toBe('~/Nookmoor/atlas-research');
    expect(shortenPath('/home/alice/work/demo')).toBe('~/work/demo');
    expect(shortenPath('/opt/data/demo')).toBe('/opt/data/demo');
  });

  it('creates task titles from the first meaningful line', () => {
    expect(makeTitle('\n# 重构首页 Hero 区域\n更多细节', '任务')).toBe('重构首页 Hero 区域');
    expect(makeTitle('**加粗** 与 `代码` 的标题', '任务')).toBe('加粗 与 代码 的标题');
    expect(makeTitle('', '新对话')).toBe('新对话');
    expect(makeTitle('一'.repeat(40), '任务')).toBe(`${'一'.repeat(26)}…`);
  });

  it('formats durations and token usage', () => {
    expect(formatDuration(420)).toBe('420ms');
    expect(formatDuration(3_000)).toBe('3.0s');
    expect(formatDuration(18_400)).toBe('18s');
    expect(formatDuration(152_000)).toBe('2m 32s');
    expect(formatTokens({ totalTokens: 20_050 })).toBe('20k tokens');
    expect(formatTokens({ inputTokens: 900, outputTokens: 99 })).toBe('999 tokens');
    expect(formatTokens({ inputTokens: 900, outputTokens: 120 })).toBe('1.0k tokens');
    expect(formatTokens({ totalTokens: 1_500_000 })).toBe('1.5M tokens');
    expect(formatTokens(null)).toBeNull();
    expect(formatTokens({})).toBeNull();
  });

  it('formats a full local date and time including year and seconds', () => {
    const iso = new Date(2026, 11, 19, 14, 5, 9).toISOString();
    const full = formatFullDateTime(iso);
    expect(full).toContain('2026');
    expect(full).toContain('14:05:09');
    expect(formatFullDateTime('invalid')).toBe('—');
    expect(formatFullDateTime(undefined)).toBe('—');
  });

  it('formats file sizes and truncates text', () => {
    expect(formatFileSize(512)).toBe('512 B');
    expect(formatFileSize(2048)).toBe('2.0 KB');
    expect(formatFileSize(3 * 1024 * 1024)).toBe('3.0 MB');
    expect(truncate('  hello   world  ', 8)).toBe('hello wo…');
    expect(truncate('short', 10)).toBe('short');
  });

  it('strips markdown for compact previews', () => {
    const text = stripMarkdown('## 标题\n\n- **重点** 与 `code`\n\n```ts\nconst a = 1\n```\n\n[链接](https://example.com)');
    expect(text).not.toContain('```');
    expect(text).not.toContain('**');
    expect(text).toContain('标题');
    expect(text).toContain('重点');
    expect(text).toContain('链接');
  });
});
