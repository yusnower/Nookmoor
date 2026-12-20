import { t, useI18n, errorMessage } from '../../lib/i18n';
import { useEffect, useState } from 'react';
import { useSelector } from '@tanstack/react-store';
import { Drawer } from '@mantine/core';
import { notifications } from '@mantine/notifications';
import { IconFlag, IconX } from '@tabler/icons-react';
import type { AppData, Bot, ChildAgent, ChildAgentStatus, Task, TaskStatus } from '../../types';
import { bridge } from '../../lib/bridge';
import { TASK_STATUS_LABEL, enabledProfiles, pickProfile, useAppData, useSetAppData } from '../../lib/appData';
import { taskAcpSnapshot, taskChildStatus } from '../../lib/taskAcp';
import { cn, truncate } from '../../lib/format';
import {
  clearDraft,
  markDraftCancelling,
  primeDraft,
  streamKey,
  streamStore,
  type StreamDraft,
} from '../../lib/streamStore';
import { useAttachments } from '../../lib/useAttachments';
import { useModelPicker } from '../../lib/useModelPicker';
import { uiActions, uiStore } from '../../lib/uiStore';
import { ChatThread } from '../chat/ChatThread';
import { Composer } from '../chat/Composer';
import { StatusPill, effectiveTaskStatus } from './TaskCard';

type TaskDrawerView = 'messages' | 'agents';

function childStatusLabel(status: ChildAgent['status']): string {
  switch (status) {
    case 'done':
      return t('status.done');
    case 'error':
      return t('status.failed');
    case 'cancelled':
      return t('status.cancelled');
    default:
      return t('status.running');
  }
}

function ChildAcpCard({
  child,
  displayStatus,
}: {
  child: ChildAgent;
  displayStatus: ChildAgentStatus;
}) {
  return (
    <section className="task-acp-card" data-testid="task-acp-child" data-child-status={displayStatus}>
      <header className="task-acp-card-head">
        <div className="task-acp-card-title">
          <strong>{child.name || t('task.child')}</strong>
          <span className="task-acp-role">{t('task.child')}</span>
        </div>
        <span className={cn('task-acp-status', displayStatus)}>{childStatusLabel(displayStatus)}</span>
      </header>
      {child.task ? <p className="task-acp-task">{truncate(child.task, 120)}</p> : null}
      {child.message?.trim() ? <p className="task-acp-message">{child.message}</p> : null}
      <div className="task-acp-logs">
        {(child.logs ?? []).length > 0 ? (
          (child.logs ?? []).map((line, index) => (
            <div key={index} className="task-acp-log-line">
              {line}
            </div>
          ))
        ) : (
          <div className="task-acp-log-line muted">{t('log.empty')}</div>
        )}
      </div>
    </section>
  );
}

function mainAcpLogs(task: Task, draft: StreamDraft | undefined, status: TaskStatus): string[] {
  const logs: string[] = [];
  if (status === 'queued') logs.push(t('log.queued'));
  else if (status === 'waiting_approval') logs.push(t('log.waiting'));
  else if (status === 'running') logs.push(t('log.running'));
  else if (status === 'review') logs.push(t('log.review'));
  else if (status === 'done') logs.push(t('log.done'));
  else if (status === 'cancelled') logs.push(t('log.cancelled'));
  else logs.push(t('log.error'));

  const steps = draft?.steps?.length ? draft.steps : task.steps;
  for (const step of steps) {
    const label =
      step.status === 'completed'
        ? t('task.complete')
        : step.status === 'failed'
          ? t('status.failure')
          : step.status === 'in_progress'
            ? t('status.active')
            : t('status.waiting');
    logs.push(`[${label}] ${step.title}`);
  }
  if (task.error) logs.push(t('log.errorDetail', { error: task.error }));
  return logs;
}

function TaskConversationDrawer({
  task,
  bot,
  data,
}: {
  task: Task;
  bot: Bot | undefined;
  data: AppData;
}) {
  const { t } = useI18n();
  const setAppData = useSetAppData();
  const drafts = useSelector(streamStore, (s) => s.drafts);
  const { text, setText, attachments, addFromPicker, addFiles, remove, clear, setAttachments } = useAttachments(`task:${task.id}`);
  const [view, setView] = useState<TaskDrawerView>('messages');
  const profiles = enabledProfiles(data);
  const initialProfileId = pickProfile(data, task.modelId)?.id ?? profiles[0]?.id ?? '';
  const [profileId, setProfileId] = useState(initialProfileId);
  const [pendingModelId, setPendingModelId] = useState<string | null>(null);
  const [pendingWeightId, setPendingWeightId] = useState<string | null>(null);

  useEffect(() => {
    setProfileId(initialProfileId);
    setPendingModelId(null);
    setPendingWeightId(null);
    setView('messages');
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [task.id]);

  const target = { kind: 'task' as const, id: task.id };
  const draft = drafts[streamKey(target)];
  const running = !!draft?.running;
  const status = effectiveTaskStatus(task, draft);
  const messages = task.messages ?? [];
  const acp = taskAcpSnapshot(task, draft, status);
  const subagents = acp.subagents;
  const activeAcpCount = acp.activeSessions;
  const mainAcpName = pickProfile(data, task.modelId)?.name ?? task.agentName ?? t('log.main');
  const mainStatusLabel =
    status === 'running'
      ? t('status.running')
      : status === 'waiting_approval'
        ? t('status.approval')
        : status === 'queued'
          ? t('status.queued')
          : TASK_STATUS_LABEL[status];
  const logs = mainAcpLogs(task, draft, status);

  const picker = useModelPicker({
    profiles,
    profileId,
    setProfileId,
    pendingModelId,
    setPendingModelId,
    pendingWeightId,
    setPendingWeightId,
    persistedMeta: task.meta ?? null,
    persistedProfileId: task.modelId,
    draft,
  });

  const send = async () => {
    if ((!text.trim() && attachments.length === 0) || !profileId) return;
    const wasRunning = running;
    const outgoingText = text;
    const outgoingAttachments = [...attachments];
    const overrides = picker.configOverrides;
    setText('');
    clear();
    if (!wasRunning) primeDraft(target, undefined, picker.profile?.name ?? null);
    try {
      const next = await bridge.sendTaskMessage(task.id, outgoingText, outgoingAttachments, profileId, overrides);
      setAppData(next);
      setPendingModelId(null);
    } catch (error) {
      if (!wasRunning) clearDraft(target);
      setText(outgoingText);
      setAttachments(outgoingAttachments);
      notifications.show({
        title: t('chat.sendFailed'),
        message: errorMessage(error),
        color: 'red',
      });
    }
  };

  const stop = async () => {
    markDraftCancelling(target);
    try {
      await bridge.cancelTarget(target);
    } catch (error) {
      notifications.show({ title: t('chat.stopFailed'), message: errorMessage(error), color: 'red' });
    }
  };

  const confirmComplete = async () => {
    try {
      const next = await bridge.completeTask(task.id);
      clearDraft(target);
      setAppData(next);
    } catch (error) {
      notifications.show({ title: t('task.completeFailed'), message: errorMessage(error), color: 'red' });
    }
  };

  return (
    <div className="task-drawer">
      <header className="task-drawer-head compact">
        <div className="task-drawer-head-copy">
          <div className="eyebrow">{bot?.name ?? 'Bot'} {t('log.conversation')}</div>
          <h2>{task.title}</h2>
        </div>
        <div className="task-drawer-head-actions">
          {status === 'review' ? (
            <button
              type="button"
              className="btn btn-ink btn-sm"
              onClick={() => void confirmComplete()}
              data-testid="task-drawer-complete"
            >
              <IconFlag size={13} stroke={2.4} /> {t('task.complete')}
            </button>
          ) : null}
          <StatusPill status={status} />
          <button
            type="button"
            className="icon-btn"
            onClick={() => uiActions.closeTaskDrawer()}
            aria-label={t('log.close')}
          >
            <IconX size={19} />
          </button>
        </div>
      </header>

      <div className="task-drawer-tabs" role="tablist" aria-label={t('log.view')}>
        <button
          type="button"
          role="tab"
          aria-selected={view === 'messages'}
          className={cn('task-drawer-tab', view === 'messages' && 'active')}
          onClick={() => setView('messages')}
          data-testid="task-drawer-tab-messages"
        >
          {t('log.messages')}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={view === 'agents'}
          className={cn('task-drawer-tab', view === 'agents' && 'active')}
          onClick={() => setView('agents')}
          data-testid="task-drawer-tab-agents"
        >
          {t('log.title')}
          <span className="task-drawer-tab-count" data-testid="task-drawer-running-count">
            {t('task.runningCount', { count: acp.running })}
          </span>
        </button>
      </div>

      {view === 'messages' ? (
        <ChatThread
          className="task-chat-thread"
          messages={messages}
          draft={draft}
          bot={bot}
          target={target}
          basePath={bot?.projectPath ?? null}
          onAnswerPermission={(t, requestId, optionId) => bridge.answerPermission(t, requestId, optionId)}
          emptyState={
            <div className="task-drawer-empty">
              <h3>{t('log.noMessages')}</h3>
              <p>{t('log.addMessage', { name: bot?.name ?? 'Bot' })}</p>
            </div>
          }
        />
      ) : (
        <div className="task-acp-view" data-testid="task-acp-view">
          <div className="task-acp-summary">
            <div className="task-acp-summary-primary">
              <div className="eyebrow">{t('log.current')}</div>
              <strong data-testid="task-acp-child-summary">
                <span data-testid="task-acp-child-total">{t('log.childCount', { count: acp.total })}</span>
                <span className="task-acp-summary-sep" aria-hidden="true">/</span>
                <span data-testid="task-acp-child-running">{t('task.runningCount', { count: acp.running })}</span>
              </strong>
            </div>
            <span className="task-acp-summary-note" data-testid="task-acp-running-summary">
              {t('log.runningCount', { count: activeAcpCount })}
            </span>
          </div>

          <div className="task-acp-list">
            <section className="task-acp-card" data-testid="task-acp-main">
              <header className="task-acp-card-head">
                <div className="task-acp-card-title">
                  <strong>{mainAcpName}</strong>
                  <span className="task-acp-role">{t('log.main')}</span>
                </div>
                <span className={cn('task-acp-status', status === 'done' ? 'done' : status === 'error' ? 'error' : status === 'cancelled' ? 'cancelled' : 'running')}>
                  {mainStatusLabel}
                </span>
              </header>
              <div className="task-acp-logs">
                {logs.map((line, index) => (
                  <div key={index} className="task-acp-log-line">
                    {line}
                  </div>
                ))}
              </div>
            </section>

            {subagents.map((child) => (
              <ChildAcpCard
                key={child.id}
                child={child}
                displayStatus={taskChildStatus(task, child, status)}
              />
            ))}

            {subagents.length === 0 ? (
              <div className="task-acp-empty">{t('log.noChildren')}</div>
            ) : null}
          </div>
        </div>
      )}

      <div className="task-drawer-composer">
        <Composer
          value={text}
          onChange={setText}
          onSend={() => void send()}
          onStop={() => void stop()}
          running={running}
          cancelling={!!draft?.cancelling}
          attachments={attachments}
          onAddAttachments={() => void addFromPicker()}
          onRemoveAttachment={remove}
          onDropFiles={(files) => void addFiles(files)}
          profiles={profiles}
          profileId={profileId}
          profileQuotas={data.profileQuotas}
          modelId={picker.currentModelId}
          weightId={picker.currentWeightId}
          meta={picker.meta}
          preparing={picker.preparing}
          onSelectModel={picker.selectModel}
          onSelectWeight={picker.selectWeight}
          onPrepareProfile={(id) => void picker.prepareProfile(id)}
          placeholder={running ? t('task.working') : t('task.followUp', { name: bot?.name ?? 'Bot' })}
          autoFocus
          testId="task-detail-composer"
        />
      </div>
    </div>
  );
}

export function TaskDetailDrawer() {
  const taskDrawerId = useSelector(uiStore, (s) => s.taskDrawerId);
  const { data } = useAppData();
  const task = data?.tasks.find((t) => t.id === taskDrawerId);
  const bot = data?.bots.find((b) => b.id === task?.botId);
  return (
    <Drawer
      opened={!!taskDrawerId && !!task}
      onClose={() => uiActions.closeTaskDrawer()}
      position="right"
      size={680}
      padding={0}
      withCloseButton={false}
      overlayProps={{ blur: 4 }}
      zIndex={3200}
      classNames={{ body: 'task-drawer-body', content: 'task-drawer-content' }}
    >
      {data && task ? <TaskConversationDrawer task={task} bot={bot} data={data} /> : null}
    </Drawer>
  );
}
