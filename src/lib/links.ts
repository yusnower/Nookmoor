export type LinkTarget = { kind: 'url'; url: string } | { kind: 'path'; path: string };

const EXTERNAL_URL_RE = /^(https?:|mailto:)/i;
const SCHEME_RE = /^[a-z][a-z0-9+.-]*:/i;
const WINDOWS_PATH_RE = /^[A-Za-z]:[\\/]/;

const FILE_EXTENSIONS = new Set([
  'ts', 'tsx', 'js', 'jsx', 'mjs', 'cjs', 'json', 'jsonl', 'md', 'markdown', 'mdx', 'txt', 'rst',
  'css', 'scss', 'sass', 'less', 'html', 'htm', 'xml', 'svg', 'vue', 'svelte', 'astro',
  'py', 'rs', 'go', 'java', 'kt', 'kts', 'swift', 'm', 'mm', 'c', 'h', 'cpp', 'hpp', 'cs', 'rb', 'php',
  'sh', 'zsh', 'bash', 'fish', 'ps1', 'bat', 'cmd', 'yml', 'yaml', 'toml', 'ini', 'cfg', 'conf', 'env', 'lock',
  'sql', 'graphql', 'gql', 'csv', 'tsv', 'log', 'pdf', 'doc', 'docx', 'xls', 'xlsx', 'ppt', 'pptx',
  'png', 'jpg', 'jpeg', 'gif', 'webp', 'bmp', 'ico', 'avif', 'tiff', 'tif', 'heic',
  'mp3', 'wav', 'm4a', 'mp4', 'mov', 'webm', 'avi', 'mkv',
  'zip', 'tar', 'gz', 'tgz', 'rar', '7z', 'dmg', 'pkg', 'app', 'exe', 'bin', 'wasm', 'map', 'ttf', 'otf', 'woff', 'woff2',
]);

export function isExternalUrl(value: string): boolean {
  return EXTERNAL_URL_RE.test(value.trim());
}

export function stripLineSuffix(value: string): string {
  const match = /^(.*?\S)(?::\d+){1,2}$/.exec(value);
  if (!match) return value;
  const base = match[1];
  // Avoid mangling drive roots such as C:.
  if (/^[A-Za-z]:$/.test(base)) return value;
  return base;
}

function decodeFileHref(value: string): string {
  let path = value.trim();
  if (path.startsWith('<') && path.endsWith('>')) path = path.slice(1, -1).trim();
  if (/^file:\/\//i.test(path)) {
    path = path.replace(/^file:\/\//i, '');
    if (/^localhost\//i.test(path)) path = path.slice('localhost'.length);
    if (/^\/[A-Za-z]:[\\/]/.test(path)) path = path.slice(1);
  } else if (/^file:/i.test(path)) {
    path = path.replace(/^file:/i, '');
  }
  try {
    return decodeURI(path);
  } catch {
    return path;
  }
}

function normalizeJoined(basePath: string, relative: string): string {
  const base = basePath.trim().replace(/\\/g, '/').replace(/\/+$/, '');
  const rel = relative.trim().replace(/\\/g, '/');
  const absolute = base.startsWith('/') || rel.startsWith('/');
  const parts = `${base}/${rel}`.split('/').filter(Boolean);
  const stack: string[] = [];
  for (const part of parts) {
    if (part === '.') continue;
    if (part === '..') {
      if (stack.length > 0 && stack[stack.length - 1] !== '~' && !/^[A-Za-z]:$/.test(stack[stack.length - 1])) {
        stack.pop();
      }
      continue;
    }
    stack.push(part);
  }
  const prefix = absolute ? '/' : '';
  return `${prefix}${stack.join('/')}`;
}

export function resolveLocalPath(raw: string, basePath?: string | null): string {
  let value = decodeFileHref(raw);
  value = stripLineSuffix(value.trim());
  if (!value) return value;
  if (value.startsWith('~') || value.startsWith('/') || WINDOWS_PATH_RE.test(value)) {
    return value;
  }
  if (basePath && basePath.trim()) {
    return normalizeJoined(basePath, value);
  }
  return value.replace(/^\.\//, '');
}

export function resolveHrefTarget(href: string, basePath?: string | null): LinkTarget | null {
  const raw = href.trim();
  if (!raw || raw.startsWith('#')) return null;
  if (isExternalUrl(raw)) return { kind: 'url', url: raw };
  if (/^file:/i.test(raw)) return { kind: 'path', path: resolveLocalPath(raw, basePath) };
  if (SCHEME_RE.test(raw)) return null;
  return { kind: 'path', path: resolveLocalPath(raw, basePath) };
}

export function looksLikeInlineTarget(value: string, basePath?: string | null): LinkTarget | null {
  const raw = value.trim();
  if (!raw || raw.includes('\n') || raw.includes('\r') || raw.length > 400) return null;
  if (isExternalUrl(raw)) return { kind: 'url', url: raw };
  if (/^file:/i.test(raw)) return { kind: 'path', path: resolveLocalPath(raw, basePath) };

  const hasWhitespace = /\s/.test(raw);
  const posixAbsolute = raw.startsWith('/') && raw.lastIndexOf('/') > 0;
  const absolutePath = raw.startsWith('~/') || posixAbsolute || /^[A-Za-z]:[\\/]/.test(raw);
  if (absolutePath) {
    if (hasWhitespace && !raw.startsWith('/Users/') && !raw.startsWith('/Volumes/')) return null;
    return { kind: 'path', path: resolveLocalPath(raw, basePath) };
  }
  if (hasWhitespace || raw.includes('://')) return null;

  if (/^\.{1,2}\/.+/.test(raw)) {
    return { kind: 'path', path: resolveLocalPath(raw, basePath) };
  }
  const stripped = stripLineSuffix(raw);
  const slashIndex = stripped.lastIndexOf('/');
  const filename = slashIndex >= 0 ? stripped.slice(slashIndex + 1) : stripped;
  const dotIndex = filename.lastIndexOf('.');
  if (dotIndex <= 0 || dotIndex === filename.length - 1) return null;
  const ext = filename.slice(dotIndex + 1).toLowerCase();
  if (!FILE_EXTENSIONS.has(ext)) return null;
  if (slashIndex < 0 && !/^[\w.@+-]+$/.test(filename)) return null;
  return { kind: 'path', path: resolveLocalPath(raw, basePath) };
}

export function fileNameOf(path: string): string {
  const normalized = path.replace(/\\/g, '/').replace(/\/+$/, '');
  const index = normalized.lastIndexOf('/');
  return index >= 0 ? normalized.slice(index + 1) : normalized;
}
