import { useI18n, errorMessage } from '../../lib/i18n';
import { Menu, Tooltip } from '@mantine/core';
import {
  IconAlertTriangle,
  IconArrowUpRight,
  IconCheck,
  IconGitFork,
  IconClockHour4,
  IconDots,
  IconLoader2,
  IconPlayerStop,
  IconPlayerStopFilled,
  IconRefresh,
  IconSparkles,
  IconTrash,
} from '@tabler/icons-react';
import type { AcpTarget, Task, TaskStatus, ToolStep } from '../../types';
import type { StreamDraft } from '../../lib/streamStore';
import { TASK_STATUS_LABEL } from '../../lib/appData';
import { cn, formatDateTime, formatDuration, formatRelativeTime, truncate } from '../../lib/format';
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
  onCancel: (task: Task) => void;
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
  onCancel,
  onAnswerPermission,
  basePath,
}: TaskCardProps) {
  const { t } = useI18n();
  const status = effectiveTaskStatus(task, draft);
  const live = !!draft?.running;
  const active = status === 'running' || status === 'queued' || status === 'waiting_approval';
  const now = useTicker(active);
  const startedAt = draft?.startedAt ?? (task.startedAt ? new Date(task.startedAt).getTime() : null);
  const elapsedMs = active && startedAt ? Math.max(0, now - startedAt) : null;

  const steps = live && draft ? draft.steps : task.steps;
  // An empty current draft belongs to the new turn, even while the persisted
  // snapshot still describes the previous turn. A queued task has no children.
  const subagents = status === 'queued' ? [] : live && draft ? draft.subagents : task.subagents ?? [];
  const runningChildren = active ? subagents.filter((child) => child.status === 'running') : [];
  const childLabel = t('task.spawned', { count: subagents.length });
  const runningLabel = t('task.runningCount', { count: runningChildren.length });
  const stopLabel = draft?.cancelling ? t('chat.stopping') : t('task.stop');
  const visibleChildren = runningChildren.slice(0, 2);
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
        if ((event.target as Element).closest('button, a, .perm-card')) return;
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
        <div className="task-card-state">
          <StatusPill status={status} />
          {active ? (
            <Tooltip label={stopLabel} withArrow={false} offset={6}>
              <button
                type="button"
                className="task-stop-btn"
                data-testid="task-stop"
                aria-label={stopLabel}
                disabled={!!draft?.cancelling}
                onClick={() => onCancel(task)}
              >
                {draft?.cancelling ? <IconLoader2 size={14} className="spin" /> : <IconPlayerStopFilled size={12} />}
              </button>
            </Tooltip>
          ) : null}
        </div>
        <div className="task-card-head-right">
          {retryable ? (
            <button
              type="button"
              className="task-retry-btn"
              onClick={() => onRetry(task.id)}
              data-testid="task-retry"
              aria-label={t('task.retry')}
            >
              <IconRefresh size={13} />
              <span className="truncate">{t('task.retry')}</span>
            </button>
          ) : null}
          {status !== 'done' ? (
            <Tooltip label={isReview ? t('task.reviewNote') : t('task.markComplete')} withArrow={false} offset={6}>
              <button
                type="button"
                className={cn('task-quick-complete', isReview && 'task-confirm-complete')}
                aria-label={isReview ? t('task.confirm') : t('task.complete')}
                onClick={() => onComplete(task)}
                data-testid={isReview ? 'task-confirm-complete' : 'task-quick-complete'}
              >
                <IconCheck size={13} stroke={2.6} />
                <span className="truncate">{isReview ? t('task.confirm') : t('task.complete')}</span>
              </button>
            </Tooltip>
          ) : null}
          <Menu position="bottom-end" offset={4} withinPortal transitionProps={{ transition: 'pop', duration: 110 }}>
            <Menu.Target>
              <button type="button" className="icon-btn sm" aria-label={t('task.actions')} data-testid="task-menu">
                <IconDots size={17} />
              </button>
            </Menu.Target>
            <Menu.Dropdown>
              <Menu.Item leftSection={<IconArrowUpRight size={15} />} onClick={() => onOpen(task.id)}>
                {t('common.viewDetails')}
              </Menu.Item>
              {!active && !retryable ? (
                <Menu.Item leftSection={<IconRefresh size={15} />} onClick={() => onRetry(task.id)}>
                  {t('task.retry')}
                </Menu.Item>
              ) : null}
              <Menu.Item
                color="red"
                leftSection={<IconTrash size={15} />}
                onClick={() => onDelete(task)}
              >
                {t('task.delete')}
              </Menu.Item>
            </Menu.Dropdown>
          </Menu>
        </div>
      </header>

      <div className="task-card-body">
        <h3 className="task-card-title" title={task.title}>{task.title}</h3>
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
              {runningChildren.length > 2 ? (
                <span className="task-live-more" title={t('task.moreRunning', { count: runningChildren.length - 2 })}>
                  +{runningChildren.length - 2}
                </span>
              ) : null}
            </div>
            {subagents.length > 0 ? (
              <div className="task-live-children" data-testid="task-live-children">
                {visibleChildren.map((child) => {
                  const latest = child.message?.trim() || child.progress || child.task || t('task.processing');
                  return (
                    <div key={child.id} className="task-live-child" data-testid="task-live-child">
                      <span className="task-live-child-dot" aria-hidden="true" />
                      <span className="task-live-child-name">{child.name || t('task.child')}</span>
                      <span className="task-live-child-progress" title={latest}>
                        {truncate(latest, 44)}
                      </span>
                    </div>
                  );
                })}
                {runningChildren.length === 0 ? (
                  <span className="task-live-child-more">{t('task.allFinished')}</span>
                ) : null}
              </div>
            ) : (
              <div className="task-live-skeleton" aria-hidden="true">
                <span />
                <span />
              </div>
            )}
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
          <time className="task-card-time" dateTime={task.createdAt} title={formatDateTime(task.createdAt)}>
            {formatRelativeTime(task.createdAt)}
          </time>
        </div>
        <span
          className={cn('task-child-counts', runningChildren.length > 0 && 'is-running')}
          data-testid="task-child-counts"
          role="img"
          aria-label={`${childLabel} · ${runningLabel}`}
          title={`${childLabel} · ${runningLabel}`}
        >
          <span className="task-child-total" data-testid="task-child-total">
            <IconGitFork size={13} aria-hidden="true" /> ACP {subagents.length}
          </span>
          <span className="task-child-running" data-testid="task-live-children-running">
            <i aria-hidden="true" />{runningChildren.length}
          </span>
        </span>
      </footer>
    </article>
  );
}

export function taskTarget(task: Task): AcpTarget {
  return { kind: 'task', id: task.id };
}
