import { useI18n } from '../../lib/i18n';
import { useEffect, useLayoutEffect, useRef, useState, type DragEvent, type KeyboardEvent, type ReactNode } from 'react';
import { Tooltip } from '@mantine/core';
import { IconArrowUp, IconLoader2, IconPaperclip, IconPlayerStopFilled } from '@tabler/icons-react';
import type { AgentProfile, Attachment, ProfileQuota, SessionMeta } from '../../types';
import { cn } from '../../lib/format';
import { continueMarkdown } from '../../lib/markdownInput';
import { useImeEnter } from '../../lib/useImeEnter';
import { useQuotaRefresh } from '../../lib/useQuotaRefresh';
import { AttachmentChip } from './Attachments';
import { ModelSelector } from './ModelSelector';
import { QuotaIndicator } from './QuotaIndicator';

export interface ComposerProps {
  value: string;
  onChange: (value: string) => void;
  onSend: () => void;
  onStop?: () => void;
  running?: boolean;
  cancelling?: boolean;
  attachments: Attachment[];
  onAddAttachments: () => void;
  onRemoveAttachment: (id: string) => void;
  onDropFiles?: (files: File[]) => void;
  profiles: AgentProfile[];
  profileId: string;
  profileQuotas?: Record<string, ProfileQuota>;
  modelId?: string | null;
  weightId?: string | null;
  meta?: SessionMeta | null;
  preparing?: Record<string, boolean>;
  onSelectModel: (profileId: string, modelId?: string) => void;
  onSelectWeight: (profileId: string, weightId: string) => void;
  onPrepareProfile?: (profileId: string) => void;
  placeholder?: string;
  autoFocus?: boolean;
  size?: 'default' | 'hero';
  disabled?: boolean;
  contextChip?: ReactNode;
  testId?: string;
}

export function Composer({
  value,
  onChange,
  onSend,
  onStop,
  running = false,
  cancelling = false,
  attachments,
  onAddAttachments,
  onRemoveAttachment,
  onDropFiles,
  profiles,
  profileId,
  profileQuotas,
  modelId,
  weightId,
  meta,
  preparing,
  onSelectModel,
  onSelectWeight,
  onPrepareProfile,
  placeholder,
  autoFocus = false,
  size = 'default',
  disabled = false,
  contextChip,
  testId = 'composer',
}: ComposerProps) {
  const { t } = useI18n();
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const bindTextarea = useImeEnter(textareaRef);
  const pendingSelectionRef = useRef<{ start: number; end: number } | null>(null);
  const [dragging, setDragging] = useState(false);
  const canSend = !disabled && !!profileId && (value.trim().length > 0 || attachments.length > 0);
  useQuotaRefresh(profileId, profileQuotas);

  useLayoutEffect(() => {
    const el = textareaRef.current;
    const pending = pendingSelectionRef.current;
    if (!el || !pending) return;
    pendingSelectionRef.current = null;
    el.focus();
    el.setSelectionRange(pending.start, pending.end);
  }, [value]);

  useEffect(() => {
    const el = textareaRef.current;
    if (!el) return;
    el.style.height = 'auto';
    const max = size === 'hero' ? 240 : 190;
    el.style.height = `${Math.min(el.scrollHeight, max)}px`;
  }, [value, size]);

  useEffect(() => {
    if (autoFocus) {
      const id = window.setTimeout(() => textareaRef.current?.focus(), 40);
      return () => window.clearTimeout(id);
    }
  }, [autoFocus]);

  const handleKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key !== 'Enter' || e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229) return;
    // Enter (or mod+Enter) sends; Shift+Enter inserts a newline or continues Markdown lists.
    if (e.shiftKey && !e.metaKey && !e.ctrlKey) {
      const el = e.currentTarget;
      const next = continueMarkdown(value, el.selectionStart ?? value.length, el.selectionEnd ?? value.length);
      if (!next) return;
      e.preventDefault();
      pendingSelectionRef.current = { start: next.selectionStart, end: next.selectionEnd };
      onChange(next.value);
      return;
    }
    e.preventDefault();
    if (e.repeat) return;
    if (canSend) onSend();
  };

  const handleDragOver = (e: DragEvent<HTMLDivElement>) => {
    if (!onDropFiles || !e.dataTransfer.types.includes('Files')) return;
    e.preventDefault();
    setDragging(true);
  };

  const handleDragLeave = (e: DragEvent<HTMLDivElement>) => {
    if (e.currentTarget.contains(e.relatedTarget as Node | null)) return;
    setDragging(false);
  };

  const handleDrop = (e: DragEvent<HTMLDivElement>) => {
    if (!onDropFiles) return;
    e.preventDefault();
    setDragging(false);
    const files = Array.from(e.dataTransfer.files);
    if (files.length) onDropFiles(files);
  };

  return (
    <div
      className={cn(
        'composer',
        size === 'hero' && 'composer-hero',
        running && 'is-running',
        dragging && 'is-dragging',
      )}
      onDragOver={handleDragOver}
      onDragLeave={handleDragLeave}
      onDrop={handleDrop}
      data-testid={testId}
    >
      {attachments.length > 0 ? (
        <div className="composer-attachments">
          {attachments.map((att) => (
            <AttachmentChip key={att.id} attachment={att} onRemove={onRemoveAttachment} />
          ))}
        </div>
      ) : null}

      <textarea
        ref={bindTextarea}
        className="composer-input"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={handleKeyDown}
        placeholder={placeholder ?? t('chat.placeholder')}
        rows={1}
        disabled={disabled}
        aria-label={placeholder ?? t('chat.placeholder')}
        data-testid={`${testId}-input`}
      />

      <div className="composer-bar">
        <div className="composer-tools">
          <Tooltip label={t('attachment.add')} withArrow={false} offset={6}>
            <button
              type="button"
              className="composer-icon-btn"
              onClick={onAddAttachments}
              disabled={disabled}
              aria-label={t('attachment.add')}
              data-testid="attach-button"
            >
              <IconPaperclip size={17} stroke={1.9} />
            </button>
          </Tooltip>
          {contextChip}
        </div>

        <div className="composer-send-area">
          <QuotaIndicator profileId={profileId} profileQuotas={profileQuotas} />
          <ModelSelector
            profiles={profiles}
            profileId={profileId}
            profileQuotas={profileQuotas}
            meta={meta}
            modelId={modelId}
            weightId={weightId}
            preparing={preparing}
            disabled={disabled || running}
            onSelect={onSelectModel}
            onSelectWeight={onSelectWeight}
            onPrepare={onPrepareProfile}
          />
          {running ? (
            <Tooltip label={cancelling ? t('chat.stopping') : t('chat.stop')} withArrow={false} offset={6}>
              <button
                type="button"
                className="send-btn stop"
                onClick={onStop}
                disabled={cancelling || !onStop}
                aria-label={t('chat.stop')}
                data-testid="stop-button"
              >
                {cancelling ? <IconLoader2 size={17} className="spin" /> : <IconPlayerStopFilled size={16} />}
              </button>
            </Tooltip>
          ) : null}
          <Tooltip label={running ? t('chat.followUp') : t('chat.send')} withArrow={false} offset={6}>
            <button
              type="button"
              className="send-btn"
              onClick={onSend}
              disabled={!canSend}
              aria-label={t('chat.send')}
              data-testid="send-button"
            >
              <IconArrowUp size={18} stroke={2.4} />
            </button>
          </Tooltip>
        </div>
      </div>

      {dragging ? (
        <div className="composer-drop">
          <IconPaperclip size={18} /> {t('attachment.drop')}
        </div>
      ) : null}
    </div>
  );
}
