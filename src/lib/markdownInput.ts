export interface MarkdownContinuation {
  value: string;
  selectionStart: number;
  selectionEnd: number;
}

interface LinePrefixMatch {
  prefix: string;
  content: string;
  nextPrefix: string;
}

const ORDERED_RE = /^(\s*)(\d+)([.)])([ \t]+)(.*)$/;
const TASK_RE = /^(\s*)([-*+])([ \t]+)\[([ xX])\]([ \t]+)(.*)$/;
const UNORDERED_RE = /^(\s*)([-*+])([ \t]+)(.*)$/;
const QUOTE_RE = /^(\s*)>[ \t]?(.*)$/;

function matchLinePrefix(before: string): LinePrefixMatch | null {
  const task = TASK_RE.exec(before);
  if (task) {
    const [, indent, marker, spacing, , , content] = task;
    return {
      prefix: `${indent}${marker}${spacing}[ ]${spacing}`,
      content,
      nextPrefix: `${indent}${marker}${spacing}[ ] `,
    };
  }

  const ordered = ORDERED_RE.exec(before);
  if (ordered) {
    const [, indent, number, delimiter, spacing, content] = ordered;
    const next = (Number.parseInt(number, 10) || 0) + 1;
    return {
      prefix: `${indent}${number}${delimiter}${spacing}`,
      content,
      nextPrefix: `${indent}${next}${delimiter}${spacing.replace(/\t/g, '  ')}`,
    };
  }

  const unordered = UNORDERED_RE.exec(before);
  if (unordered) {
    const [, indent, marker, spacing, content] = unordered;
    return {
      prefix: `${indent}${marker}${spacing}`,
      content,
      nextPrefix: `${indent}${marker}${spacing}`,
    };
  }

  const quote = QUOTE_RE.exec(before);
  if (quote) {
    const [, indent, content] = quote;
    return {
      prefix: `${indent}> `,
      content,
      nextPrefix: `${indent}> `,
    };
  }

  return null;
}

/**
 * Applies basic Markdown list/quote continuation when Shift+Enter is pressed in a textarea.
 * Returns null when the line is not a list/quote, or when the selection is not collapsed,
 * so the browser's default newline insertion can take over.
 */
export function continueMarkdown(
  text: string,
  selectionStart: number,
  selectionEnd = selectionStart,
): MarkdownContinuation | null {
  if (selectionStart !== selectionEnd) return null;
  const cursor = Math.max(0, Math.min(selectionStart, text.length));
  const lineStart = text.lastIndexOf('\n', cursor - 1) + 1;
  const lineEndIndex = text.indexOf('\n', cursor);
  const lineEnd = lineEndIndex === -1 ? text.length : lineEndIndex;
  const before = text.slice(lineStart, cursor);
  const after = text.slice(cursor, lineEnd);
  const match = matchLinePrefix(before);
  if (!match) return null;

  const emptyItem = match.content.trim().length === 0 && after.trim().length === 0;
  if (emptyItem) {
    // Pressing Shift+Enter on an empty list/quote item exits the list by clearing the line.
    const value = text.slice(0, lineStart) + text.slice(lineEnd);
    return { value, selectionStart: lineStart, selectionEnd: lineStart };
  }

  const insertion = `\n${match.nextPrefix}`;
  const value = text.slice(0, cursor) + insertion + after + text.slice(lineEnd);
  const nextCursor = cursor + insertion.length;
  return { value, selectionStart: nextCursor, selectionEnd: nextCursor };
}
