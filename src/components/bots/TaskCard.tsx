import { useI18n, errorMessage } from '../../lib/i18n';
import { useState } from 'react';
import { Menu, Tooltip } from '@mantine/core';
import {
  IconAlertTriangle,
  IconArrowUpRight,
  IconCheck,
  IconChevronDown,
  IconClipboardCheck,
  IconClockHour4,
  IconDots,
  IconFlag,
  IconLoader2,
  IconMessage2,
  IconPlayerStop,
  IconPlayerStopFilled,
  IconRefresh,
  IconShieldCheck,
  IconSparkles,
  IconTrash,
} from '@tabler/icons-react';
import type { AcpTarget, Task, TaskStatus, ToolStep } from '../../types';
import type { StreamDraft } from '../../lib/streamStore';
import { TASK_STATUS_LABEL } from '../../lib/appData';
import { cn, formatDuration, formatFullDateTime, formatRelativeTime, truncate } from '../../lib/format';
import { useTicker } from '../../lib/useTicker';
import { Markdown } from '../Markdown';
import { PermissionCard } from '../chat/PermissionCard';

interface TaskCardProps {
  task: Task;
  modelName: string;
  draft?: StreamDraft | null;
  onOpen: (id: string) => void;
  onRetry: (id: string) => void;
  onComplete: (task: Task) => void;
  onDelete: (task: Task) => void;
  onRequestStop: (task: Task) => void;
  onAnswerPermission: (requestId: string, optionId: string | null) => Promise<void>;
  basePath?: string | null;
}

export function effectiveTaskStatus(task: Task, draft?: StreamDraft | null): TaskStatus {
  if (draft?.running) {
    // A locally primed draft has no messageId yet; keep showing `queued` until the backend
    // actually starts the turn (e.g. while waiting for an agent concurrency slot).
    if (!draft.messageId && task.status === 'queued') return 'queued';
    return draft.permission ? 'waiting_approval' : 'running';
  }
  return task.status;
}

export function isActiveTaskStatus(status: TaskStatus): boolean {
  return status === 'running' || status === 'queued' || status === 'waiting_approval';
}

function StatusGlyph({ status, size = 14 }: { status: TaskStatus; size?: number }) {
  switch (status) {
    case 'running':
      return <IconLoader2 size={size} className="spin" aria-hidden="true" />;
    case 'queued':
      return <IconClockHour4 size={size} aria-hidden="true" />;
    case 'waiting_approval':
      return <IconShieldCheck size={size} aria-hidden="true" />;
    case 'review':
      return <IconClipboardCheck size={size} aria-hidden="true" />;
    case 'error':
      return <IconAlertTriangle size={size} stroke={2.2} aria-hidden="true" />;
    case 'cancelled':
      return <IconPlayerStop size={size} aria-hidden="true" />;
    case 'done':
      return <IconCheck size={size} stroke={2.6} aria-hidden="true" />;
  }
}

export function StatusPill({ status, label }: { status: TaskStatus; label?: string }) {
  const text = label ?? TASK_STATUS_LABEL[status];
  if (status === 'done') {
    return (
      <span className="pill pill-done task-status-pill">
        <IconCheck size={12} stroke={2.6} /> {text}
      </span>
    );
  }
  if (status === 'review') {
    return (
      <span className="pill pill-review task-status-pill" data-testid="status-review">
        <span className="pill-dot" /> {text}
      </span>
    );
  }
  if (status === 'error') {
    return (
      <span className="pill pill-error task-status-pill">
        <IconAlertTriangle size={12} stroke={2.2} /> {text}
      </span>
    );
  }
  if (status === 'waiting_approval') {
    return (
      <span className="pill pill-approval task-status-pill">
        <span className="pill-dot pulse-dot" /> {text}
      </span>
    );
  }
  if (status === 'running' || status === 'queued') {
    return (
      <span className="pill pill-running task-status-pill">
        <IconLoader2 size={12} className="spin" /> {text}
      </span>
    );
  }
  return (
    <span className="pill pill-neutral task-status-pill">
      <span className="pill-dot" /> {text}
    </span>
  );
}

function ActiveTaskAction({
  status,
  cancelling,
  onRequestStop,
}: {
  status: TaskStatus;
  cancelling: boolean;
  onRequestStop: () => void;
}) {
  const { t } = useI18n();
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);
  const statusText = cancelling ? t('chat.stopping') : TASK_STATUS_LABEL[status];
  const hint = cancelling ? t('chat.stopping') : t('task.stopHint');
  return (
    <Tooltip
      label={hint}
      withArrow={false}
      offset={6}
      opened={!cancelling && (hovered || focused)}
    >
      <button
        type="button"
        className={cn('task-action-main', 'is-active', cancelling && 'is-cancelling')}
        data-testid="task-action-primary"
        data-action="stop"
        data-status={status}
        aria-label={`${statusText} · ${hint}`}
        aria-busy={cancelling || undefined}
        disabled={cancelling}
        onMouseEnter={() => setHovered(true)}
        onMouseLeave={() => setHovered(false)}
        onFocus={() => setFocused(true)}
        onBlur={() => setFocused(false)}
        onClick={(event) => {
          event.stopPropagation();
          setHovered(false);
          setFocused(false);
          onRequestStop();
        }}
      >
        <span className="task-action-glyph" aria-hidden="true">
          <span className="task-action-glyph-status">
            <StatusGlyph status={status} size={12} />
          </span>
          <span className="task-action-glyph-stop">
            {cancelling ? (
              <IconLoader2 size={12} className="spin" />
            ) : (
              <IconPlayerStopFilled size={11} />
            )}
          </span>
        </span>
        <span>{statusText}</span>
      </button>
    </Tooltip>
  );
}

function CreatedTime({ createdAt }: { createdAt: string }) {
  const [open, setOpen] = useState(false);
  const full = formatFullDateTime(createdAt);
  return (
    <Tooltip label={full} opened={open} withArrow={false} offset={6}>
      <time
        className="task-card-time"
        dateTime={createdAt}
        tabIndex={0}
        aria-label={full}
        onMouseEnter={() => setOpen(true)}
        onMouseLeave={() => setOpen(false)}
        onFocus={() => setOpen(true)}
        onBlur={() => setOpen(false)}
      >
        {formatRelativeTime(createdAt)}
      </time>
    </Tooltip>
  );
}

function LiveBars() {
  return (
    <span className="activity-bars" aria-hidden="true">
      <i />
      <i />
      <i />
      <i />
    </span>
  );
}

function activeStepTitle(steps: ToolStep[]): string | null {
  const active = [...steps].reverse().find((s) => s.status === 'in_progress' || s.status === 'pending');
  return active?.title ?? null;
}

export function TaskCard({
  task,
  modelName,
  draft,
  onOpen,
  onRetry,
  onComplete,
  onDelete,
  onRequestStop,
  onAnswerPermission,
  basePath,
}: TaskCardProps) {
  const { t } = useI18n();
  const status = effectiveTaskStatus(task, draft);
  const live = !!draft?.running;
  const active = isActiveTaskStatus(status);
  const cancelling = !!draft?.cancelling;
  const now = useTicker(active);
  const startedAt = draft?.startedAt ?? (task.startedAt ? new Date(task.startedAt).getTime() : null);
  const elapsedMs = active && startedAt ? Math.max(0, now - startedAt) : null;

  const steps = live && draft ? draft.steps : task.steps;
  const result = task.result ?? '';
  const showResult = status === 'done' || status === 'review';
  const showPrompt = task.prompt.replace(/\s+/g, ' ').trim() !== task.title.trim();
  const permission = draft?.running ? draft.permission : task.pendingPermission;
  const currentStep = activeStepTitle(steps);
  const durationText = formatDuration(active ? elapsedMs : task.durationMs);
  const isReview = status === 'review';
  const retryable = status === 'error' || status === 'cancelled';

  return (
    <article
      className={cn('task-card fade-up clickable', `status-${status}`, live && 'is-live')}
      data-testid="task-card"
      data-task-id={task.id}
      data-status={status}
      role="button"
      aria-label={task.title}
      tabIndex={0}
      onClick={(event) => {
        if (!event.currentTarget.contains(event.target as Node)) return;
        if ((event.target as Element).closest('button, a, .perm-card, .task-card-status-icon')) return;
        onOpen(task.id);
      }}
      onKeyDown={(event) => {
        if (event.target !== event.currentTarget || event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229) return;
        if (event.key === 'Enter' || event.key === ' ') {
          event.preventDefault();
          onOpen(task.id);
        }
      }}
    >
      <header className="task-card-head">
        <span
          className={cn('task-card-status-icon', `is-${status}`)}
          role="img"
          aria-label={TASK_STATUS_LABEL[status]}
          title={TASK_STATUS_LABEL[status]}
          data-testid="task-status-icon"
          data-status={status}
          onClick={(event) => event.stopPropagation()}
        >
          <StatusGlyph status={status} />
        </span>
        <h3 className="task-card-title" title={task.title}>{task.title}</h3>
        <div className="task-card-head-right">
          <Menu position="bottom-end" offset={4} withinPortal transitionProps={{ transition: 'pop', duration: 110 }}>
            <Menu.Target>
              <button type="button" className="icon-btn sm" aria-label={t('task.actions')} data-testid="task-menu">
                <IconDots size={17} />
              </button>
            </Menu.Target>
            <Menu.Dropdown>
              <Menu.Item
                leftSection={<IconArrowUpRight size={15} />}
                onClick={(event) => {
                  event.stopPropagation();
                  onOpen(task.id);
                }}
                data-testid="task-menu-view"
              >
                {t('common.viewDetails')}
              </Menu.Item>
              <Menu.Item
                color="red"
                leftSection={<IconTrash size={15} />}
                onClick={(event) => {
                  event.stopPropagation();
                  onDelete(task);
                }}
                data-testid="task-menu-delete"
              >
                {t('task.delete')}
              </Menu.Item>
            </Menu.Dropdown>
          </Menu>
        </div>
      </header>

      <div className="task-card-body">
        {showPrompt ? <p className="task-card-prompt">{task.prompt}</p> : null}

        {status === 'waiting_approval' && permission ? (
          <PermissionCard
            request={permission}
            onAnswer={(requestId, optionId) => onAnswerPermission(requestId, optionId)}
          />
        ) : null}

        {status === 'running' || status === 'queued' ? (
          <div className="task-live" data-testid="task-live">
            <div className="task-live-head">
              <LiveBars />
              <span className="task-live-text">
                {status === 'queued'
                  ? t('task.preparing')
                  : currentStep
                    ? truncate(currentStep, 44)
                    : steps.length > 0
                      ? t('task.collecting')
                      : t('task.analyzing')}
              </span>
            </div>
          </div>
        ) : null}

        {showResult ? (
          result.trim() ? (
            <div className="task-result-wrap">
              <Markdown content={result} compact className="task-result-md" basePath={basePath} />
            </div>
          ) : (
            <div className="task-result-empty">
              {isReview ? t('task.awaitingReview') : t('task.noText')}
            </div>
          )
        ) : null}

        {isReview && result.trim() ? (
          <p className="task-review-note" data-testid="task-review-note">{t('task.reviewNote')}</p>
        ) : null}

        {status === 'error' ? (
          <div className="task-error-box" data-testid="task-error">
            <span className="task-error-icon">
              <IconAlertTriangle size={16} />
            </span>
            <p>{task.error ? errorMessage(task.error) : t('task.unfinished')}</p>
          </div>
        ) : null}

        {status === 'cancelled' ? (
          <div className="task-cancelled-box">
            <IconPlayerStop size={15} />
            <span>{t('task.stopped')}</span>
          </div>
        ) : null}
      </div>

      <footer className="task-card-foot">
        <div className="task-card-meta">
          <span className="task-meta-model" title={modelName}>
            <IconSparkles size={13} />
            <span className="truncate">{modelName}</span>
          </span>
          {durationText ? (
            <span className="task-meta-item" data-testid="task-duration">
              <IconClockHour4 size={12} /> {durationText}
            </span>
          ) : null}
          <CreatedTime createdAt={task.createdAt} />
        </div>
        <div className="task-action-group" data-testid="task-actions" onClick={(event) => event.stopPropagation()}>
          {active ? (
            <ActiveTaskAction
              status={status}
              cancelling={cancelling}
              onRequestStop={() => onRequestStop(task)}
            />
          ) : isReview ? (
            <button
              type="button"
              className="task-action-main is-complete"
              aria-label={t('task.complete')}
              onClick={(event) => {
                event.stopPropagation();
                onComplete(task);
              }}
              data-testid="task-action-primary"
              data-action="complete"
            >
              <IconFlag size={13} stroke={2.4} aria-hidden="true" />
              <span className="truncate">{t('task.complete')}</span>
            </button>
          ) : retryable ? (
            <button
              type="button"
              className="task-action-main is-retry"
              aria-label={t('task.retry')}
              onClick={(event) => {
                event.stopPropagation();
                onRetry(task.id);
              }}
              data-testid="task-action-primary"
              data-action="retry"
            >
              <IconRefresh size={13} aria-hidden="true" />
              <span className="truncate">{t('task.retry')}</span>
            </button>
          ) : (
            <span
              className="task-action-main is-passive"
              role="status"
              aria-label={TASK_STATUS_LABEL[status]}
              data-testid="task-action-primary"
              data-action="status"
              data-status={status}
            >
              <StatusGlyph status={status} size={13} />
              <span className="truncate">{TASK_STATUS_LABEL[status]}</span>
            </span>
          )}
          <Menu position="bottom-end" offset={4} withinPortal transitionProps={{ transition: 'pop', duration: 110 }}>
            <Menu.Target>
              <button
                type="button"
                className="task-action-caret"
                aria-label={t('task.moreActions')}
                data-testid="task-action-menu"
                onClick={(event) => event.stopPropagation()}
              >
                <IconChevronDown size={13} stroke={2.4} />
              </button>
            </Menu.Target>
            <Menu.Dropdown>
              <Menu.Item
                leftSection={<IconMessage2 size={15} />}
                onClick={(event) => {
                  event.stopPropagation();
                  onOpen(task.id);
                }}
                data-testid="task-action-append"
              >
                {t('task.appendMessage')}
              </Menu.Item>
              {active ? (
                <Menu.Item
                  leftSection={<IconPlayerStop size={15} />}
                  onClick={(event) => {
                    event.stopPropagation();
                    onRequestStop(task);
                  }}
                  data-testid="task-action-stop"
                >
                  {t('task.stopEarly')}
                </Menu.Item>
              ) : null}
              {!active && !retryable ? (
                <Menu.Item
                  leftSection={<IconRefresh size={15} />}
                  onClick={(event) => {
                    event.stopPropagation();
                    onRetry(task.id);
                  }}
                  data-testid="task-action-retry"
                >
                  {t('task.retry')}
                </Menu.Item>
              ) : null}
              {!active && retryable ? (
                <Menu.Item
                  leftSection={<IconFlag size={15} />}
                  onClick={(event) => {
                    event.stopPropagation();
                    onComplete(task);
                  }}
                  data-testid="task-action-complete"
                >
                  {t('task.complete')}
                </Menu.Item>
              ) : null}
            </Menu.Dropdown>
          </Menu>
        </div>
      </footer>
    </article>
  );
}

export function taskTarget(task: Task): AcpTarget {
  return { kind: 'task', id: task.id };
}
