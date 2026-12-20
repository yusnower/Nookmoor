import { discardInput } from '../../lib/useComposerInput';
import { formatNumber, useI18n, errorMessage } from '../../lib/i18n';
import { useMemo, useRef, useState } from 'react';
import { useSelector } from '@tanstack/react-store';
import { notifications } from '@mantine/notifications';
import { IconArrowRight, IconShieldCheck, IconSparkles } from '@tabler/icons-react';
import type { AppData, Bot, Task } from '../../types';
import { bridge } from '../../lib/bridge';
import { pickProfile, useSetAppData } from '../../lib/appData';
import { TASK_FILTERS, taskMatchesFilter, type TaskFilterKey } from '../../lib/taskFilters';
import {
  clearDraft,
  clearDraftCancelling,
  markDraftCancelling,
  primeDraftIfIdle,
  streamKey,
  streamStore,
} from '../../lib/streamStore';
import { activeTaskTurnToken } from '../../lib/taskAcp';
import { uiActions } from '../../lib/uiStore';
import { cn, truncate } from '../../lib/format';
import { TaskComposer } from './TaskComposer';
import { TaskCard, effectiveTaskStatus, isActiveTaskStatus } from './TaskCard';

export function TaskBoard({ bot, data }: { bot: Bot; data: AppData }) {
  const { t } = useI18n();
  const setAppData = useSetAppData();
  const drafts = useSelector(streamStore, (s) => s.drafts);
  const [filter, setFilter] = useState<TaskFilterKey>('unfinished');
  const latestState = useRef({ data, drafts });
  latestState.current = { data, drafts };
  const profiles = data.profiles.filter((p) => p.enabled);

  const botTasks = useMemo(
    () =>
      data.tasks
        .filter((t) => t.botId === bot.id)
        .sort((a, b) => new Date(b.createdAt).getTime() - new Date(a.createdAt).getTime()),
    [data.tasks, bot.id],
  );

  const withStatus = useMemo(
    () =>
      botTasks.map((task) => ({
        task,
        status: effectiveTaskStatus(task, drafts[`task:${task.id}`]),
      })),
    [botTasks, drafts],
  );

  const counts = useMemo(() => {
    const result: Record<TaskFilterKey, number> = { unfinished: 0, active: 0, approval: 0, done: 0, error: 0 };
    for (const item of withStatus) {
      if (item.status !== 'done') result.unfinished += 1;
      if (item.status === 'running' || item.status === 'queued') result.active += 1;
      if (item.status === 'waiting_approval') result.approval += 1;
      if (item.status === 'done') result.done += 1;
      if (item.status === 'error' || item.status === 'cancelled') result.error += 1;
    }
    return result;
  }, [withStatus]);

  const visible = useMemo(
    () => withStatus.filter((item) => taskMatchesFilter(item.status, filter)),
    [withStatus, filter],
  );

  const handleDispatch = async (
    prompt: string,
    modelId: string,
    configOverrides?: Record<string, string | boolean>,
  ): Promise<boolean> => {
    try {
      const before = new Set(data.tasks.map((t) => t.id));
      const next = await bridge.createTask({ botId: bot.id, prompt, modelId, configOverrides });
      setAppData(next);
      const created = next.tasks.find((t) => !before.has(t.id));
      if (created) {
        const target = { kind: 'task' as const, id: created.id };
        // turn_started may arrive before createTask resolves on the desktop runtime.
        primeDraftIfIdle(target, undefined, pickProfile(next, modelId)?.name ?? null);
        if (next.settings.autoOpenTaskDetail) uiActions.openTaskDrawer(created.id);
      }
      setFilter('unfinished');
      return true;
    } catch (error) {
      notifications.show({
        title: t('task.sendFailed'),
        message: errorMessage(error),
        color: 'red',
      });
      return false;
    }
  };

  const handleRetry = async (task: Task) => {
    const target = { kind: 'task' as const, id: task.id };
    clearDraft(target);
    try {
      const next = await bridge.retryTask(task.id);
      setAppData(next);
      // Keep an early real draft (with messageId) instead of overwriting it with a local prime.
      primeDraftIfIdle(target, undefined, pickProfile(next, task.modelId)?.name ?? null);
      setFilter('unfinished');
    } catch (error) {
      notifications.show({
        title: t('task.retryFailed'),
        message: errorMessage(error),
        color: 'red',
      });
    }
  };

  const handleComplete = async (task: Task) => {
    const target = { kind: 'task' as const, id: task.id };
    try {
      const next = await bridge.completeTask(task.id);
      clearDraft(target);
      setAppData(next);
    } catch (error) {
      notifications.show({
        title: t('task.completeFailed'),
        message: errorMessage(error),
        color: 'red',
      });
    }
  };

  const handleDelete = (task: Task) => {
    uiActions.confirm({
      title: () => t('task.deleteQuestion'),
      message: () => t('task.deleteWarning', { title: truncate(task.title, 32) }),
      confirmLabel: () => t('task.delete'),
      tone: 'danger',
      onConfirm: async () => {
        try {
          const next = await bridge.deleteTask(task.id);
          discardInput(`task:${task.id}`);
          clearDraft({ kind: 'task', id: task.id });
          setAppData(next);
        } catch (error) {
          notifications.show({ title: t('common.deleteFailed'), message: errorMessage(error), color: 'red' });
        }
      },
    });
  };

  const handleCancel = async (task: Task, expectedTurnToken?: string) => {
    const target = { kind: 'task' as const, id: task.id };
    const draft = latestState.current.drafts[streamKey(target)];
    if (draft?.cancelling) return;
    if (expectedTurnToken && draft && draft.turnToken !== expectedTurnToken) return;
    const cancelToken = draft?.turnToken;
    markDraftCancelling(target);
    try {
      await bridge.cancelTarget(target);
    } catch (error) {
      clearDraftCancelling(target, cancelToken);
      notifications.show({ title: t('task.stopFailed'), message: errorMessage(error), color: 'red' });
    }
  };

  const handleStopRequest = (task: Task) => {
    const target = { kind: 'task' as const, id: task.id };
    const snapshot = latestState.current;
    const currentTask = snapshot.data.tasks.find((item) => item.id === task.id) ?? task;
    const draft = snapshot.drafts[streamKey(target)];
    if (!isActiveTaskStatus(effectiveTaskStatus(currentTask, draft)) || draft?.cancelling) return;
    const token = activeTaskTurnToken(currentTask, draft);
    const taskTitle = truncate(currentTask.title, 32);
    uiActions.confirm({
      title: () => t('task.stopQuestion'),
      message: () => t('task.stopWarning', { title: taskTitle }),
      confirmLabel: () => t('task.stop'),
      tone: 'danger',
      onConfirm: async () => {
        const latest = latestState.current;
        const latestTask = latest.data.tasks.find((item) => item.id === task.id);
        if (!latestTask) return;
        const latestDraft = latest.drafts[streamKey(target)];
        if (!isActiveTaskStatus(effectiveTaskStatus(latestTask, latestDraft))) return;
        // The turn may have finished and a newer turn may have started while the dialog was open.
        if (activeTaskTurnToken(latestTask, latestDraft) !== token) return;
        if (latestDraft?.cancelling) return;
        await handleCancel(latestTask, latestDraft?.turnToken);
      },
    });
  };

  return (
    <div className="task-board" data-testid="task-board">
      <div className="task-board-top">
        <div className="task-filters">
          <div className="task-filter-tabs" role="tablist" aria-label={t('task.filter')}>
            {TASK_FILTERS.map((f) => (
              <button
                key={f.key}
                type="button"
                role="tab"
                aria-selected={filter === f.key}
                className={cn('task-filter-tab', filter === f.key && 'active')}
                onClick={() => setFilter(f.key)}
                data-testid={`task-filter-${f.key}`}
              >
                {f.label}
                <span className="task-filter-count">{formatNumber(counts[f.key])}</span>
              </button>
            ))}
          </div>
        </div>
      </div>

      <div className="task-scroll">
        {botTasks.length === 0 ? (
          <div className="task-empty fade-up" data-testid="task-empty">
            <div className="task-empty-art" aria-hidden="true">
              <span className="task-empty-card c1">
                <span className="task-empty-line w60" />
                <span className="task-empty-line w90" />
                <span className="task-empty-line w45" />
                <span className="task-empty-chip" />
              </span>
              <span className="task-empty-card c2">
                <span className="task-empty-line w45" />
                <span className="task-empty-line w75" />
                <span className="task-empty-chip warm" />
              </span>
              <span className="task-empty-badge">
                <IconSparkles size={18} />
              </span>
            </div>
            <h3>{t('task.first', { name: bot.name })}</h3>
            <p>
              {t('task.firstHint', { name: bot.name })}
            </p>
            <div className="task-empty-points">
              <span>
                <IconSparkles size={14} /> {t('task.pointResult')}
              </span>
              <span>
                <IconShieldCheck size={14} /> {t('task.pointApprove')}
              </span>
              <span>
                <IconArrowRight size={14} /> {t('task.pointLogs')}
              </span>
            </div>
          </div>
        ) : visible.length === 0 ? (
          <div className="task-empty small fade-up" data-testid="task-empty">
            <h3>{filter === 'unfinished' ? t('task.noUnfinished') : t('task.noMatch')}</h3>
            <p>
              {filter === 'unfinished'
                ? t('task.keepCompleted')
                : t('task.switchFilter')}
            </p>
            <button
              type="button"
              className="btn btn-soft btn-sm"
              onClick={() => setFilter(filter === 'unfinished' ? 'done' : 'unfinished')}
            >
              {filter === 'unfinished' ? t('task.viewCompleted') : t('task.viewOpen')}
            </button>
          </div>
        ) : (
          <div className="task-grid" data-testid="task-grid">
            {visible.map(({ task }) => (
              <TaskCard
                key={task.id}
                task={task}
                modelName={pickProfile(data, task.modelId)?.name ?? task.agentName ?? 'ACP Agent'}
                draft={drafts[streamKey({ kind: 'task', id: task.id })]}
                onOpen={(id) => uiActions.openTaskDrawer(id)}
                onRetry={() => void handleRetry(task)}
                onComplete={(item) => void handleComplete(item)}
                onDelete={handleDelete}
                onRequestStop={handleStopRequest}
                onAnswerPermission={(requestId, optionId) =>
                  bridge.answerPermission({ kind: 'task', id: task.id }, requestId, optionId)
                }
                basePath={bot.projectPath}
              />
            ))}
          </div>
        )}
      </div>

      <div className="task-board-composer" data-testid="task-board-composer">
        <TaskComposer bot={bot} profiles={profiles} profileQuotas={data.profileQuotas} onSubmit={handleDispatch} />
      </div>
    </div>
  );
}
