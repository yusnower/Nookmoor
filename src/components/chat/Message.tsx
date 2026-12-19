import { useI18n, errorMessage } from '../../lib/i18n';
import { useState } from 'react';
import { Tooltip } from '@mantine/core';
import {
  IconAlertTriangle,
  IconCheck,
  IconCopy,
  IconSparkles,
} from '@tabler/icons-react';
import type {
  AccentKey,
  Bot,
  ChatMessage,
  PermissionRequestInfo,
  ToolStep,
  UsageInfo,
} from '../../types';
import { accent } from '../../lib/accents';
import { cn, formatClock, formatDuration, formatTokens } from '../../lib/format';
import type { StreamDraft } from '../../lib/streamStore';
import { BotAvatar } from '../BotAvatar';
import { Markdown } from '../Markdown';
import { ActivityCollapse } from './Activity';
import { AttachmentRow } from './Attachments';
import { PermissionCard } from './PermissionCard';

/* --------------------------------- user ----------------------------------- */

export function UserMessage({ message }: { message: ChatMessage }) {
  const hasAttachments = !!message.attachments?.length;
  return (
    <div className="msg msg-user fade-up" data-testid="user-message">
      <div className="msg-user-bubble">
        {hasAttachments ? <AttachmentRow attachments={message.attachments} tone="on-dark" align="right" /> : null}
        {message.content ? <div className="msg-user-text">{message.content}</div> : null}
      </div>
      <div className="msg-user-time">{formatClock(message.createdAt)}</div>
    </div>
  );
}

/* -------------------------------- assistant -------------------------------- */

function TypingDots({ label }: { label: string }) {
  return (
    <div className="typing-row" data-testid="typing-indicator">
      <span className="typing-dots" aria-hidden="true">
        <i />
        <i />
        <i />
      </span>
      <span>{label}</span>
    </div>
  );
}

function AssistantAvatar({
  bot,
  agentAccent,
}: {
  bot?: Bot | null;
  agentAccent?: AccentKey | null;
}) {
  if (bot) {
    return <BotAvatar avatar={bot.avatar} accentKey={bot.accent} size={32} radius={11} />;
  }
  const a = accent(agentAccent ?? 'ink');
  return (
    <span className="assistant-avatar" style={{ background: a.bg, color: a.fg }} aria-hidden="true">
      <IconSparkles size={15} stroke={2} />
    </span>
  );
}

export interface AssistantMessageProps {
  bot?: Bot | null;
  agentAccent?: AccentKey | null;
  agentName?: string | null;
  modelName?: string | null;
  content: string;
  reasoning?: string;
  steps?: ToolStep[];
  permissionHistory?: ChatMessage['permissionHistory'];
  status?: ChatMessage['status'];
  error?: string | null;
  durationMs?: number | null;
  usage?: UsageInfo | null;
  createdAt?: string | null;
  streaming?: boolean;
  permission?: PermissionRequestInfo | null;
  basePath?: string | null;
  onAnswerPermission?: (requestId: string, optionId: string | null) => Promise<void> | void;
}

export function AssistantMessage({
  bot,
  agentAccent,
  agentName,
  modelName,
  content,
  reasoning,
  steps,
  permissionHistory,
  status,
  error,
  durationMs,
  usage,
  createdAt,
  streaming = false,
  permission,
  basePath,
  onAnswerPermission,
}: AssistantMessageProps) {
  const { t } = useI18n();
  const [copied, setCopied] = useState(false);
  const tokens = formatTokens(usage);
  const duration = formatDuration(durationMs);
  const author = bot?.name ?? agentName ?? 'Assistant';

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(content);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1400);
    } catch {
      // ignore clipboard failures
    }
  };

  const hasActivity =
    streaming ||
    (steps?.length ?? 0) > 0 ||
    !!reasoning ||
    (permissionHistory?.length ?? 0) > 0;
  const hasText = content.trim().length > 0;

  return (
    <div className={cn('msg msg-assistant', streaming && 'is-streaming')} data-testid="assistant-message">
      <AssistantAvatar bot={bot} agentAccent={agentAccent} />
      <div className="msg-assistant-body">
        <div className="msg-assistant-head">
          <span className="msg-author">{author}</span>
          {modelName ? <span className="msg-model">{modelName}</span> : null}
          {createdAt ? <span className="msg-time">{formatClock(createdAt)}</span> : null}
        </div>

        {hasActivity ? (
          <ActivityCollapse
            steps={steps}
            reasoning={reasoning}
            permissionHistory={permissionHistory}
            running={streaming}
            basePath={basePath}
          />
        ) : null}

        {permission && onAnswerPermission ? (
          <PermissionCard request={permission} onAnswer={onAnswerPermission} />
        ) : null}

        {hasText ? (
          <div className="msg-assistant-content">
            <Markdown content={content} basePath={basePath} />
            {streaming ? <span className="stream-caret" aria-hidden="true" /> : null}
          </div>
        ) : streaming && !permission ? (
          <TypingDots label={steps?.length ? t('task.collecting') : t('chat.thinking')} />
        ) : null}

        {status === 'error' ? (
          <div className="msg-error" data-testid="message-error">
            <IconAlertTriangle size={16} />
            <div>
              <strong>{t('chat.error')}</strong>
              <p>{error ? errorMessage(error) : t('chat.errorHint')}</p>
            </div>
          </div>
        ) : null}

        {status === 'cancelled' ? (
          <div className="msg-stopped">
            <span className="msg-stopped-dot" /> {t('chat.stopped')}
          </div>
        ) : null}

        {!streaming && hasText && status !== 'error' ? (
          <div className="msg-actions">
            <Tooltip label={copied ? t('common.copied') : t('chat.copyReply')} withArrow={false} offset={6}>
              <button type="button" className="msg-action-btn" onClick={() => void copy()} aria-label={t('chat.copyReply')}>
                {copied ? <IconCheck size={14} /> : <IconCopy size={14} />}
              </button>
            </Tooltip>
            {duration ? <span>{duration}</span> : null}
            {duration && tokens ? <span className="dot-sep" /> : null}
            {tokens ? <span>{tokens}</span> : null}
          </div>
        ) : null}
      </div>
    </div>
  );
}

/* ------------------------------ streaming draft ---------------------------- */

export function StreamingMessage({
  draft,
  bot,
  agentAccent,
  basePath,
  onAnswerPermission,
}: {
  draft: StreamDraft;
  bot?: Bot | null;
  agentAccent?: AccentKey | null;
  basePath?: string | null;
  onAnswerPermission: (requestId: string, optionId: string | null) => Promise<void> | void;
}) {
  const modelOption = draft.meta?.configOptions?.find((o) => o.category === 'model' || o.id === 'model');
  let modelName: string | null = null;
  if (modelOption && typeof modelOption.currentValue === 'string') {
    for (const entry of modelOption.options ?? []) {
      if ('options' in entry) {
        const found = entry.options.find((o) => o.value === modelOption.currentValue);
        if (found) {
          modelName = found.name;
          break;
        }
      } else if (entry.value === modelOption.currentValue) {
        modelName = entry.name;
        break;
      }
    }
  }
  return (
    <AssistantMessage
      bot={bot}
      agentAccent={agentAccent}
      agentName={draft.agentName}
      modelName={modelName}
      content={draft.assistantText}
      reasoning={draft.reasoning}
      steps={draft.steps}
      createdAt={new Date(draft.startedAt).toISOString()}
      streaming
      permission={draft.permission}
      basePath={basePath}
      onAnswerPermission={onAnswerPermission}
    />
  );
}

/** Renders a persisted assistant message from thread history. */
export function PersistedAssistantMessage({
  message,
  bot,
  agentAccent,
  basePath,
}: {
  message: ChatMessage;
  bot?: Bot | null;
  agentAccent?: AccentKey | null;
  basePath?: string | null;
}) {
  return (
    <AssistantMessage
      bot={bot}
      agentAccent={agentAccent}
      agentName={message.agentName}
      modelName={message.modelName}
      content={message.content}
      reasoning={message.reasoning}
      steps={message.steps}
      permissionHistory={message.permissionHistory}
      status={message.status}
      error={message.error}
      durationMs={message.durationMs}
      usage={message.usage}
      createdAt={message.createdAt}
      basePath={basePath}
    />
  );
}


