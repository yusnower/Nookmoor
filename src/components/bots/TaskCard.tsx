import { useMemo, useState } from 'react';
import { Menu, Tooltip } from '@mantine/core';
import {
  IconAlertTriangle,
  IconArrowUpRight,
  IconCheck,
  IconChevronDown,
  IconClockHour4,
  IconDots,
  IconLoader2,
  IconPlayerStop,
  IconRefresh,
  IconSparkles,
  IconTrash,
} from '@tabler/icons-react';
import type { AcpTarget, Task, TaskStatus, ToolStep } from '../../types';
import type { StreamDraft } from '../../lib/streamStore';
import { TASK_STATUS_LABEL } from '../../lib/appData';
import { cn, formatDuration, formatRelativeTime, truncate } from '../../lib/format';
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
  const [expanded, setExpanded] = useState(false);
  const status = effectiveTaskStatus(task, draft);
  const live = !!draft?.running;
  const active = status === 'running' || status === 'queued' || status === 'waiting_approval';
  const now = useTicker(live || status === 'queued');
  const startedAt = draft?.startedAt ?? (task.startedAt ? new Date(task.startedAt).getTime() : null);
  const elapsedMs = active && startedAt ? Math.max(0, now - startedAt) : null;

  const steps = live && draft ? draft.steps : task.steps;
  const subagents = draft?.subagents ?? task.subagents ?? [];
  const runningChildren = subagents.filter((child) => child.status === 'running');
  const visibleChildren = runningChildren.slice(0, 2);
  const result = task.result ?? '';
  const showResult = status === 'done' || status === 'review';
  const isResultLong = useMemo(() => result.length > 150 || result.split('\n').length > 6, [result]);
  const showPrompt = task.prompt.replace(/\s+/g, ' ').trim() !== task.title.trim();
  const permission = draft?.running ? draft.permission : task.pendingPermission;
  const currentStep = activeStepTitle(steps);
  const durationText =
    live || status === 'queued'
      ? elapsedMs != null
        ? formatDuration(elapsedMs)
        : null
      : formatDuration(task.durationMs);

  return (
    <article
      className={cn('task-card fade-up clickable', `status-${status}`, live && 'is-live')}
      data-testid="task-card"
      data-task-id={task.id}
      data-status={status}
      role="button"
      tabIndex={0}
      onClick={(event) => {
        if ((event.target as HTMLElement).closest('button, a, .perm-card')) return;
        onOpen(task.id);
      }}
      onKeyDown={(event) => {
        if (event.target !== event.currentTarget) return;
        if (event.key === 'Enter' || event.key === ' ') {
          event.preventDefault();
          onOpen(task.id);
        }
      }}
    >
      <header className="task-card-head">
        <StatusPill status={status} />
        <div className="task-card-head-right">
          {status !== 'done' ? (
            <Tooltip label="直接标记为完成" withArrow={false} offset={6}>
              <button
                type="button"
                className="task-quick-complete"
                onClick={() => onComplete(task)}
                data-testid="task-quick-complete"
              >
                <IconCheck size={12} stroke={2.6} /> 完成
              </button>
            </Tooltip>
          ) : null}
          <span className="task-card-time" title={task.createdAt}>
            {formatRelativeTime(task.createdAt)}
          </span>
          <Menu position="bottom-end" offset={4} withinPortal transitionProps={{ transition: 'pop', duration: 110 }}>
            <Menu.Target>
              <button type="button" className="icon-btn sm" aria-label="任务操作" data-testid="task-menu">
                <IconDots size={17} />
              </button>
            </Menu.Target>
            <Menu.Dropdown>
              <Menu.Item leftSection={<IconArrowUpRight size={15} />} onClick={() => onOpen(task.id)}>
                查看详情
              </Menu.Item>
              {!active ? (
                <Menu.Item leftSection={<IconRefresh size={15} />} onClick={() => onRetry(task.id)}>
                  重新执行
                </Menu.Item>
              ) : (
                <Menu.Item leftSection={<IconPlayerStop size={15} />} onClick={() => onCancel(task)}>
                  停止任务
                </Menu.Item>
              )}
              <Menu.Item
                color="red"
                leftSection={<IconTrash size={15} />}
                onClick={() => onDelete(task)}
              >
                删除任务
              </Menu.Item>
            </Menu.Dropdown>
          </Menu>
        </div>
      </header>

      <div className="task-card-body">
        <button type="button" className="task-card-title" onClick={() => onOpen(task.id)}>
          {task.title}
        </button>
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
                  ? '正在准备执行环境…'
                  : currentStep
                    ? truncate(currentStep, 44)
                    : steps.length > 0
                      ? '正在整理结果…'
                      : '正在理解任务与项目上下文…'}
              </span>
              {elapsedMs != null ? <span className="task-live-time">{formatDuration(elapsedMs)}</span> : null}
            </div>
            {subagents.length > 0 ? (
              <div className="task-live-children" data-testid="task-live-children">
                <div className="task-live-children-head">
                  <span>已派发 {subagents.length} 个子 ACP</span>
                  <span data-testid="task-live-children-running">{runningChildren.length} 个进行中</span>
                </div>
                {visibleChildren.map((child) => {
                  const latest = child.message?.trim() || child.progress || child.task || '正在处理…';
                  return (
                    <div key={child.id} className="task-live-child" data-testid="task-live-child">
                      <span className="task-live-child-dot" aria-hidden="true" />
                      <span className="task-live-child-name">{child.name || '子 ACP'}</span>
                      <span className="task-live-child-progress" title={latest}>
                        {truncate(latest, 44)}
                      </span>
                    </div>
                  );
                })}
                {runningChildren.length > 2 ? (
                  <span className="task-live-child-more">另有 {runningChildren.length - 2} 个进行中</span>
                ) : runningChildren.length === 0 ? (
                  <span className="task-live-child-more">子 ACP 已全部结束，等待整理结果…</span>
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
            <div className={cn('task-result-wrap', expanded && 'expanded')}>
              <Markdown content={result} compact className="task-result-md" basePath={basePath} />
              {!expanded && isResultLong ? <div className="task-result-fade" /> : null}
            </div>
          ) : (
            <div className="task-result-empty">
              {status === 'review' ? 'Agent 已完成执行，等待你检查后确认完成。' : '任务已完成，Agent 没有返回文本结果。'}
            </div>
          )
        ) : null}

        {showResult && isResultLong ? (
          <button type="button" className="task-expand-btn" onClick={() => setExpanded((v) => !v)}>
            {expanded ? '收起结果' : '展开完整结果'}
            <IconChevronDown size={14} className={cn('task-expand-chevron', expanded && 'open')} />
          </button>
        ) : null}

        {status === 'review' ? (
          <div className="task-review-bar" data-testid="task-review-note">
            <span className="task-review-note">Agent 已完成执行，请检查结果后确认完成。</span>
            <button
              type="button"
              className="btn btn-ink btn-sm task-confirm-complete"
              onClick={() => onComplete(task)}
              data-testid="task-confirm-complete"
            >
              <IconCheck size={13} stroke={2.6} /> 确认完成
            </button>
          </div>
        ) : null}

        {status === 'error' ? (
          <div className="task-error-box" data-testid="task-error">
            <span className="task-error-icon">
              <IconAlertTriangle size={16} />
            </span>
            <div>
              <strong>执行异常</strong>
              <p>{task.error || 'Agent 未能完成这个任务。'}</p>
            </div>
          </div>
        ) : null}

        {status === 'cancelled' ? (
          <div className="task-cancelled-box">
            <IconPlayerStop size={15} />
            <span>任务已停止，没有生成交付结果。</span>
          </div>
        ) : null}
      </div>

      <footer className="task-card-foot">
        <div className="task-card-meta">
          <span className="task-meta-model">
            <IconSparkles size={13} />
            <span className="truncate">{modelName}</span>
          </span>
          {durationText ? (
            <>
              <span className="dot-sep" />
              <span className="task-meta-item">
                <IconClockHour4 size={12} /> {durationText}
              </span>
            </>
          ) : null}
        </div>

        <div className="task-card-actions">
          {status === 'error' || status === 'cancelled' ? (
            <>
              <button type="button" className="task-link-btn" onClick={() => onOpen(task.id)}>
                详情
              </button>
              <button
                type="button"
                className="btn btn-ink btn-sm"
                onClick={() => onRetry(task.id)}
                data-testid="task-retry"
              >
                <IconRefresh size={14} /> 重新执行
              </button>
            </>
          ) : status === 'running' || status === 'queued' ? (
            <>
              <Tooltip label="停止任务" withArrow={false} offset={6}>
                <button
                  type="button"
                  className="icon-btn sm task-stop-btn"
                  onClick={() => onCancel(task)}
                  aria-label="停止任务"
                  disabled={!!draft?.cancelling}
                >
                  {draft?.cancelling ? (
                    <IconLoader2 size={15} className="spin" />
                  ) : (
                    <IconPlayerStop size={15} />
                  )}
                </button>
              </Tooltip>
              <button type="button" className="task-link-btn" onClick={() => onOpen(task.id)}>
                查看详情 <IconArrowUpRight size={13} />
              </button>
            </>
          ) : status === 'waiting_approval' ? (
            <>
              <Tooltip label="停止任务" withArrow={false} offset={6}>
                <button
                  type="button"
                  className="icon-btn sm task-stop-btn"
                  onClick={() => onCancel(task)}
                  aria-label="停止任务"
                  disabled={!!draft?.cancelling}
                >
                  {draft?.cancelling ? (
                    <IconLoader2 size={15} className="spin" />
                  ) : (
                    <IconPlayerStop size={15} />
                  )}
                </button>
              </Tooltip>
              <button type="button" className="task-link-btn" onClick={() => onOpen(task.id)}>
                查看详情 <IconArrowUpRight size={13} />
              </button>
            </>
          ) : (
            <button
              type="button"
              className="task-detail-link"
              onClick={() => onOpen(task.id)}
              data-testid="task-open-detail"
            >
              查看详情 <IconArrowUpRight size={14} />
            </button>
          )}
        </div>
      </footer>
    </article>
  );
}

export function taskTarget(task: Task): AcpTarget {
  return { kind: 'task', id: task.id };
}
