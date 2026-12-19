import { useI18n } from '../lib/i18n';
import {
  Children,
  createContext,
  isValidElement,
  memo,
  useContext,
  useEffect,
  useRef,
  useState,
  type ComponentPropsWithoutRef,
  type ReactNode,
} from 'react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import rehypeHighlight from 'rehype-highlight';
import { IconCheck, IconCopy, IconFileText } from '@tabler/icons-react';
import { bridge } from '../lib/bridge';
import { cn } from '../lib/format';
import {
  fileNameOf,
  looksLikeInlineTarget,
  resolveHrefTarget,
  resolveLocalPath,
} from '../lib/links';
import { openLinkTarget } from '../lib/openTarget';

const CodeBlockContext = createContext(false);
const MarkdownBasePathContext = createContext<string | null | undefined>(undefined);

function childrenToText(children: ReactNode): string {
  if (typeof children === 'string' || typeof children === 'number') return String(children);
  if (Array.isArray(children)) return children.map(childrenToText).join('');
  if (isValidElement<{ children?: ReactNode }>(children)) return childrenToText(children.props.children);
  return '';
}

function CodeBlock({ children, node: _node, ...rest }: ComponentPropsWithoutRef<'pre'> & { node?: unknown }) {
  const { t } = useI18n();
  const preRef = useRef<HTMLPreElement>(null);
  const [copied, setCopied] = useState(false);

  let language = '';
  const first = Children.toArray(children)[0];
  if (isValidElement<{ className?: string }>(first)) {
    const match = /language-([\w-]+)/.exec(first.props.className ?? '');
    if (match) language = match[1];
  }

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(preRef.current?.innerText ?? '');
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      // Clipboard can be unavailable in sandboxed webviews; ignore silently.
    }
  };

  return (
    <div className="md-code">
      <div className="md-code-bar">
        <span>{language || 'code'}</span>
        <button type="button" className="md-code-copy" onClick={() => void copy()} aria-label={t('code.copy')}>
          {copied ? <IconCheck size={13} /> : <IconCopy size={13} />}
          {copied ? t('common.copied') : t('common.copy')}
        </button>
      </div>
      <CodeBlockContext.Provider value={true}>
        <pre ref={preRef} {...rest}>
          {children}
        </pre>
      </CodeBlockContext.Provider>
    </div>
  );
}

function TableBlock({ children, node: _node, ...rest }: ComponentPropsWithoutRef<'table'> & { node?: unknown }) {
  return (
    <div className="md-table-wrap">
      <table {...rest}>{children}</table>
    </div>
  );
}

function markdownUrlTransform(url: string): string {
  const trimmed = url.trim();
  if (/^(?:javascript|vbscript):/i.test(trimmed) || /^data:text\/html/i.test(trimmed)) return '';
  return url;
}

function Anchor({ children, node: _node, href, onClick, ...rest }: ComponentPropsWithoutRef<'a'> & { node?: unknown }) {
  const { t } = useI18n();
  const basePath = useContext(MarkdownBasePathContext);
  const target = href ? resolveHrefTarget(href, basePath) : null;
  const title =
    target?.kind === 'url'
      ? t('link.open', { url: target.url })
      : target?.kind === 'path'
        ? t('file.open', { path: target.path })
        : href;
  return (
    <a
      {...rest}
      href={href}
      target="_blank"
      rel="noreferrer noopener"
      title={title}
      onClick={(event) => {
        onClick?.(event);
        if (event.defaultPrevented) return;
        if (target) {
          event.preventDefault();
          event.stopPropagation();
          void openLinkTarget(target);
        } else if (href && !href.startsWith('#')) {
          event.preventDefault();
        }
      }}
    >
      {children}
    </a>
  );
}

function InlineCode({ children, node: _node, className, ...rest }: ComponentPropsWithoutRef<'code'> & { node?: unknown }) {
  const { t } = useI18n();
  const inCodeBlock = useContext(CodeBlockContext);
  const basePath = useContext(MarkdownBasePathContext);
  if (inCodeBlock) {
    return (
      <code className={className} {...rest}>
        {children}
      </code>
    );
  }
  const raw = childrenToText(children).trim();
  const target = looksLikeInlineTarget(raw, basePath);
  if (!target) {
    return (
      <code className={className} {...rest}>
        {children}
      </code>
    );
  }
  return (
    <button
      type="button"
      className="md-inline-link"
      title={target.kind === 'url' ? t('link.open', { url: target.url }) : t('file.open', { path: target.path })}
      onClick={(event) => {
        event.stopPropagation();
        void openLinkTarget(target);
      }}
      data-testid="markdown-inline-link"
    >
      <code className={className} {...rest}>
        {children}
      </code>
    </button>
  );
}

function MarkdownImage({
  src,
  alt,
  node: _node,
  ...rest
}: ComponentPropsWithoutRef<'img'> & { node?: unknown }) {
  const { t } = useI18n();
  const basePath = useContext(MarkdownBasePathContext);
  const rawSrc = typeof src === 'string' ? src.trim() : '';
  const remote = /^(https?:|data:|blob:)/i.test(rawSrc);
  const localPath = !remote && rawSrc ? resolveLocalPath(rawSrc, basePath) : '';
  const [dataUrl, setDataUrl] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    if (remote || !localPath) return;
    let alive = true;
    setDataUrl(null);
    setFailed(false);
    bridge
      .readLocalImage(localPath)
      .then((url) => {
        if (alive) setDataUrl(url);
      })
      .catch(() => {
        if (alive) setFailed(true);
      });
    return () => {
      alive = false;
    };
  }, [remote, localPath]);

  if (remote) {
    return <img src={rawSrc} alt={alt ?? ''} loading="lazy" {...rest} />;
  }
  if (!localPath) return null;
  if (dataUrl) {
    return (
      <button
        type="button"
        className="md-image-button"
        title={t('file.system', { path: localPath })}
        onClick={(event) => {
          event.stopPropagation();
          void openLinkTarget({ kind: 'path', path: localPath });
        }}
        data-testid="markdown-image"
      >
        <img src={dataUrl} alt={alt ?? ''} {...rest} />
      </button>
    );
  }
  return (
    <button
      type="button"
      className={cn('md-file-chip', failed && 'is-fallback')}
      title={t('file.open', { path: localPath })}
      onClick={(event) => {
        event.stopPropagation();
        void openLinkTarget({ kind: 'path', path: localPath });
      }}
      data-testid="markdown-file-link"
    >
      <IconFileText size={14} />
      <span>{alt?.trim() || fileNameOf(localPath)}</span>
      <small>{failed ? t('file.click') : t('common.loading')}</small>
    </button>
  );
}

const components = {
  pre: CodeBlock,
  table: TableBlock,
  a: Anchor,
  code: InlineCode,
  img: MarkdownImage,
};

export interface MarkdownProps {
  content: string;
  className?: string;
  compact?: boolean;
  /** Project/conversation directory used to resolve relative file links and images. */
  basePath?: string | null;
}

function MarkdownInner({ content, className, compact, basePath }: MarkdownProps) {
  return (
    <MarkdownBasePathContext.Provider value={basePath}>
      <div className={cn('md', compact && 'md-compact', className)}>
        <ReactMarkdown
          remarkPlugins={[remarkGfm]}
          rehypePlugins={[[rehypeHighlight, { detect: true, ignoreMissing: true }]]}
          urlTransform={markdownUrlTransform}
          components={components}
        >
          {content || ''}
        </ReactMarkdown>
      </div>
    </MarkdownBasePathContext.Provider>
  );
}

export const Markdown = memo(MarkdownInner);
