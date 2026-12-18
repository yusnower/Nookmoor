import { useEffect, useState } from 'react';
import { useSelector } from '@tanstack/react-store';
import { Drawer } from '@mantine/core';
import { notifications } from '@mantine/notifications';
import { IconCheck, IconX } from '@tabler/icons-react';
import type { AppData, Bot, ChildAgent, Task, TaskStatus } from '../../types';
import { bridge } from '../../lib/bridge';
import { TASK_STATUS_LABEL, enabledProfiles, pickProfile, useAppData, useSetAppData } from '../../lib/appData';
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
      return '已完成';
    case 'error':
      return '出错';
    case 'cancelled':
      return '已取消';
    default:
      return '运行中';
  }
}

function mainAcpLogs(task: Task, draft: StreamDraft | undefined, status: TaskStatus): string[] {
  const logs: string[] = [];
  if (status === 'queued') logs.push('状态：排队中');
  else if (status === 'waiting_approval') logs.push('状态：等待权限确认');
  else if (status === 'running') logs.push('状态：运行中');
  else if (status === 'review') logs.push('状态：执行完成，等待用户确认');
  else if (status === 'done') logs.push('状态：已完成');
  else if (status === 'cancelled') logs.push('状态：已取消');
  else logs.push('状态：执行异常');

  const steps = draft?.steps?.length ? draft.steps : task.steps;
  for (const step of steps) {
    const label =
      step.status === 'completed'
        ? '完成'
        : step.status === 'failed'
          ? '失败'
          : step.status === 'in_progress'
            ? '进行中'
            : '等待';
    logs.push(`[${label}] ${step.title}`);
  }
  if (task.error) logs.push(`错误：${task.error}`);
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
  const setAppData = useSetAppData();
  const drafts = useSelector(streamStore, (s) => s.drafts);
  const { attachments, addFromPicker, addFiles, remove, clear, setAttachments } = useAttachments();
  const [text, setText] = useState('');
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
    setText('');
    setView('messages');
    clear();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [task.id]);

  const target = { kind: 'task' as const, id: task.id };
  const draft = drafts[streamKey(target)];
  const running = !!draft?.running;
  const status = effectiveTaskStatus(task, draft);
  const messages = task.messages ?? [];
  const subagents = draft?.subagents ?? task.subagents ?? [];
  const mainRunning = status === 'running' || status === 'waiting_approval';
  const runningChildren = subagents.filter((child) => child.status === 'running');
  const runningAcpCount = (mainRunning ? 1 : 0) + runningChildren.length;
  const mainAcpName = pickProfile(data, task.modelId)?.name ?? task.agentName ?? '主 ACP';
  const mainStatusLabel =
    status === 'running'
      ? '运行中'
      : status === 'waiting_approval'
        ? '待确认'
        : status === 'queued'
          ? '排队中'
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
        title: '消息发送失败',
        message: error instanceof Error ? error.message : String(error),
        color: 'red',
      });
    }
  };

  const stop = async () => {
    markDraftCancelling(target);
    try {
      await bridge.cancelTarget(target);
    } catch (error) {
      notifications.show({ title: '停止生成失败', message: String(error), color: 'red' });
    }
  };

  const confirmComplete = async () => {
    try {
      const next = await bridge.completeTask(task.id);
      clearDraft(target);
      setAppData(next);
    } catch (error) {
      notifications.show({ title: '无法完成任务', message: String(error), color: 'red' });
    }
  };

  return (
    <div className="task-drawer">
      <header className="task-drawer-head compact">
        <div className="task-drawer-head-copy">
          <div className="eyebrow">{bot?.name ?? 'Bot'} · 任务会话</div>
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
              <IconCheck size={13} stroke={2.6} /> 确认完成
            </button>
          ) : null}
          <StatusPill status={status} />
          <button
            type="button"
            className="icon-btn"
            onClick={() => uiActions.closeTaskDrawer()}
            aria-label="关闭任务详情"
          >
            <IconX size={19} />
          </button>
        </div>
      </header>

      <div className="task-drawer-tabs" role="tablist" aria-label="任务详情视图">
        <button
          type="button"
          role="tab"
          aria-selected={view === 'messages'}
          className={cn('task-drawer-tab', view === 'messages' && 'active')}
          onClick={() => setView('messages')}
          data-testid="task-drawer-tab-messages"
        >
          消息
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={view === 'agents'}
          className={cn('task-drawer-tab', view === 'agents' && 'active')}
          onClick={() => setView('agents')}
          data-testid="task-drawer-tab-agents"
        >
          ACP 日志
          <span className="task-drawer-tab-count" data-testid="task-drawer-running-count">
            {runningAcpCount} 运行中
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
              <h3>这段任务会话还没有记录</h3>
              <p>在下方输入消息，继续和 {bot?.name ?? 'Bot'} 讨论或追加新的要求。</p>
            </div>
          }
        />
      ) : (
        <div className="task-acp-view" data-testid="task-acp-view">
          <div className="task-acp-summary">
            <div>
              <div className="eyebrow">当前运行</div>
              <strong data-testid="task-acp-running-summary">{runningAcpCount} 个 ACP 正在运行</strong>
            </div>
            <span className="task-acp-summary-note">共派出 {subagents.length} 个子 ACP</span>
          </div>

          <div className="task-acp-list">
            <section className="task-acp-card" data-testid="task-acp-main">
              <header className="task-acp-card-head">
                <div className="task-acp-card-title">
                  <strong>{mainAcpName}</strong>
                  <span className="task-acp-role">主 ACP</span>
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
              <section className="task-acp-card" key={child.id} data-testid="task-acp-child" data-child-status={child.status}>
                <header className="task-acp-card-head">
                  <div className="task-acp-card-title">
                    <strong>{child.name || '子 ACP'}</strong>
                    <span className="task-acp-role">子 ACP</span>
                  </div>
                  <span className={cn('task-acp-status', child.status)}>{childStatusLabel(child.status)}</span>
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
                    <div className="task-acp-log-line muted">暂无日志</div>
                  )}
                </div>
              </section>
            ))}

            {subagents.length === 0 ? (
              <div className="task-acp-empty">当前没有派出子 ACP，Agent 直接在主会话中执行任务。</div>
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
          placeholder={running ? '正在执行…' : `继续和 ${bot?.name ?? 'Bot'} 对话…`}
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
