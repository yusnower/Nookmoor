import { describe, expect, it } from 'vitest';
import { looksLikeInlineTarget, resolveHrefTarget, resolveLocalPath, stripLineSuffix } from './links';

describe('markdown link targets', () => {
  it('resolves external URLs and local file hrefs', () => {
    expect(resolveHrefTarget('https://example.com/a?b=1')).toEqual({
      kind: 'url',
      url: 'https://example.com/a?b=1',
    });
    expect(resolveHrefTarget('/Users/demo/report.pdf')).toEqual({
      kind: 'path',
      path: '/Users/demo/report.pdf',
    });
    expect(resolveHrefTarget('file:///Users/demo/my%20file.pdf')).toEqual({
      kind: 'path',
      path: '/Users/demo/my file.pdf',
    });
    expect(resolveHrefTarget('src/App.tsx', '/Users/demo/project')).toEqual({
      kind: 'path',
      path: '/Users/demo/project/src/App.tsx',
    });
    expect(resolveHrefTarget('javascript:alert(1)')).toBeNull();
    expect(resolveHrefTarget('#section')).toBeNull();
  });

  it('normalizes relative paths and tilde base paths', () => {
    expect(resolveLocalPath('../docs/a.md:12:3', '/Users/demo/project/src/app')).toBe('/Users/demo/project/src/docs/a.md');
    expect(resolveLocalPath('./out.png', '~/Nookmoor/aurora-web')).toBe('~/Nookmoor/aurora-web/out.png');
    expect(resolveLocalPath('file://localhost/Users/demo/a.png')).toBe('/Users/demo/a.png');
    expect(stripLineSuffix('/tmp/a.ts:9')).toBe('/tmp/a.ts');
    expect(stripLineSuffix('C:/a/b.ts:9:2')).toBe('C:/a/b.ts');
  });

  it('detects inline code file paths and URLs without linking ordinary code', () => {
    expect(looksLikeInlineTarget('src/components/App.tsx', '/Users/demo/project')).toEqual({
      kind: 'path',
      path: '/Users/demo/project/src/components/App.tsx',
    });
    expect(looksLikeInlineTarget('/Users/demo/preview.png')).toEqual({
      kind: 'path',
      path: '/Users/demo/preview.png',
    });
    expect(looksLikeInlineTarget('README.md', '/Users/demo/project')).toEqual({
      kind: 'path',
      path: '/Users/demo/project/README.md',
    });
    expect(looksLikeInlineTarget('http://127.0.0.1:5200/view')).toEqual({
      kind: 'url',
      url: 'http://127.0.0.1:5200/view',
    });
    expect(looksLikeInlineTarget('quota/status')).toBeNull();
    expect(looksLikeInlineTarget('/usage')).toBeNull();
    expect(looksLikeInlineTarget('pnpm build')).toBeNull();
    expect(looksLikeInlineTarget('const a = 1;')).toBeNull();
  });
});
