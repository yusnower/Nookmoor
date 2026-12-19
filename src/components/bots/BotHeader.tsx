import { discardInput } from '../../lib/useComposerInput';
import { useI18n, defaultRole, errorMessage } from '../../lib/i18n';
import { useSelector } from '@tanstack/react-store';
import { useNavigate } from '@tanstack/react-router';
import { Menu, Tooltip } from '@mantine/core';
import { notifications } from '@mantine/notifications';
import {
  IconArrowUpRight,
  IconCheck,
  IconCopy,
  IconDots,
  IconEraser,
  IconFolder,
  IconFolderOpen,
  IconLayoutKanban,
  IconMessage2,
  IconPencil,
  IconTrash,
} from '@tabler/icons-react';
import { useState } from 'react';
import type { AppData, Bot } from '../../types';
import { bridge } from '../../lib/bridge';
import { useSetAppData } from '../../lib/appData';
import { clearDraft, streamStore } from '../../lib/streamStore';
import { uiActions } from '../../lib/uiStore';
import { cn, shortenPath } from '../../lib/format';
import { BotAvatar } from '../BotAvatar';

interface BotHeaderProps {
  bot: Bot;
  data: AppData;
  tab: 'chat' | 'tasks';
  onTabChange: (tab: 'chat' | 'tasks') => void;
}

export function BotHeader({ bot, data, tab, onTabChange }: BotHeaderProps) {
  const { t } = useI18n();
  const navigate = useNavigate();
  const setAppData = useSetAppData();
  const drafts = useSelector(streamStore, (s) => s.drafts);
  const [copied, setCopied] = useState(false);

  const botTasks = data.tasks.filter((t) => t.botId === bot.id);
  let activeCount = 0;
  let taskApprovalCount = 0;
  let liveActivity: 'running' | 'approval' | null = null;
  for (const task of botTasks) {
    const draft = drafts[`task:${task.id}`];
    if (draft?.running) {
      activeCount += 1;
      if (draft.permission) {
        taskApprovalCount += 1;
        liveActivity = 'approval';
      } else if (!liveActivity) {
        liveActivity = 'running';
      }
    } else if (task.status === 'waiting_approval') {
      activeCount += 1;
      taskApprovalCount += 1;
      liveActivity = 'approval';
    } else if (task.status === 'running' || task.status === 'queued') {
      activeCount += 1;
      if (!liveActivity) liveActivity = 'running';
    }
  }
  const chatDraft = drafts[`bot_chat:${bot.id}`];
  const chatRunning = !!chatDraft?.running;
  if (chatRunning) {
    if (chatDraft?.permission) {
      liveActivity = 'approval';
    } else if (!liveActivity) {
      liveActivity = 'running';
    }
  }
  const chatCount = data.botChats[bot.id]?.messages.length ?? 0;

  const openFolder = async () => {
    try {
      await bridge.openPath(bot.projectPath);
    } catch (error) {
      notifications.show({ title: t('bot.openFailed'), message: errorMessage(error), color: 'red' });
    }
  };

  const copyPath = async () => {
    try {
      await navigator.clipboard.writeText(bot.projectPath);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1400);
    } catch {
      notifications.show({ title: t('common.copyFailed'), message: t('common.noClipboard'), color: 'red' });
    }
  };

  const clearChat = () => {
    uiActions.confirm({
      title: () => t('bot.clearQuestion', { name: bot.name }),
      message: () => t('bot.clearWarning'),
      confirmLabel: () => t('bot.clear'),
      tone: 'danger',
      onConfirm: async () => {
        try {
          const next = await bridge.clearBotChat(bot.id);
          discardInput(`bot:${bot.id}`);
          clearDraft({ kind: 'bot_chat', id: bot.id });
          setAppData(next);
          notifications.show({ title: t('bot.cleared'), message: t('bot.startAgain', { name: bot.name }), color: 'green' });
        } catch (error) {
          notifications.show({ title: t('bot.clearFailed'), message: errorMessage(error), color: 'red' });
        }
      },
    });
  };

  const removeBot = () => {
    uiActions.confirm({
      title: () => t('common.deleteNamed', { name: bot.name }),
      message: () => t('bot.deleteWarning', { name: bot.name, count: botTasks.length, path: shortenPath(bot.projectPath) }),
      confirmLabel: () => t('bot.delete'),
      tone: 'danger',
      onConfirm: async () => {
        try {
          const next = await bridge.deleteBot(bot.id);
          discardInput(`bot:${bot.id}`);
          discardInput(`new-task:${bot.id}`);
          for (const task of botTasks) {
            discardInput(`task:${task.id}`);
            clearDraft({ kind: 'task', id: task.id });
          }
          clearDraft({ kind: 'bot_chat', id: bot.id });
          setAppData(next);
          notifications.show({ title: t('common.deletedNamed', { name: bot.name }), message: t('bot.filesKept'), color: 'green' });
          void navigate({ to: '/bots' });
        } catch (error) {
          notifications.show({ title: t('bot.deleteFailed'), message: errorMessage(error), color: 'red' });
        }
      },
    });
  };

  return (
    <header className="bot-header" data-testid="bot-header">
      <div className="bot-header-main">
        <BotAvatar avatar={bot.avatar} accentKey={bot.accent} size={40} radius={13} activity={liveActivity} />
        <div className="bot-header-copy">
          <div className="bot-header-title-row">
            <h1>{bot.name}</h1>
            {bot.role ? <span className="bot-role-tag">{defaultRole(bot)}</span> : null}
          </div>
          <Tooltip label={t('bot.projectFolder', { path: bot.projectPath })} withArrow={false} offset={6}>
            <button type="button" className="bot-project-inline" onClick={() => void openFolder()}>
              <IconFolder size={13} />
              <span className="truncate">{shortenPath(bot.projectPath)}</span>
              <IconArrowUpRight size={11} />
            </button>
          </Tooltip>
        </div>
      </div>

      <div className="bot-segmented" role="tablist" aria-label={t('bot.mode')}>
        <button
          type="button"
          role="tab"
          aria-selected={tab === 'chat'}
          className={cn('bot-seg-btn', tab === 'chat' && 'active')}
          onClick={() => onTabChange('chat')}
          data-testid="tab-chat"
        >
          <IconMessage2 size={15} />
          {t('bot.chat')}
          {chatRunning ? (
            chatDraft?.permission ? <span className="bot-seg-dot approval" /> : <span className="bot-seg-dot" />
          ) : null}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={tab === 'tasks'}
          className={cn('bot-seg-btn', tab === 'tasks' && 'active')}
          onClick={() => onTabChange('tasks')}
          data-testid="tab-tasks"
        >
          <IconLayoutKanban size={15} />
          {t('bot.tasks')}
          {taskApprovalCount > 0 ? (
            <span className="bot-seg-badge approval" data-testid="tab-approval-badge">
              {taskApprovalCount}
            </span>
          ) : activeCount > 0 ? (
            <span className="bot-seg-badge">{activeCount}</span>
          ) : null}
        </button>
      </div>

      <div className="bot-header-actions">
        <Tooltip label={t('bot.memory')} withArrow={false} offset={6}>
          <button type="button" className="icon-btn header-icon-btn" onClick={() => void openFolder()} aria-label={t('bot.openFolder')}>
            <IconFolderOpen size={17} />
          </button>
        </Tooltip>
        <Tooltip label={t('bot.edit')} withArrow={false} offset={6}>
          <button
            type="button"
            className="icon-btn header-icon-btn"
            onClick={() => uiActions.openBotModal(bot)}
            aria-label={t('bot.edit')}
            data-testid="edit-bot-button"
          >
            <IconPencil size={16} />
          </button>
        </Tooltip>
        <Menu position="bottom-end" offset={6} withinPortal transitionProps={{ transition: 'pop', duration: 120 }}>
          <Menu.Target>
            <button type="button" className="icon-btn header-icon-btn" aria-label={t('bot.more')} data-testid="bot-menu">
              <IconDots size={18} />
            </button>
          </Menu.Target>
          <Menu.Dropdown>
            <Menu.Item leftSection={<IconPencil size={15} />} onClick={() => uiActions.openBotModal(bot)}>
              {t('bot.edit')}
            </Menu.Item>
            <Menu.Item
              leftSection={copied ? <IconCheck size={15} /> : <IconCopy size={15} />}
              onClick={() => void copyPath()}
            >
              {copied ? t('bot.pathCopied') : t('bot.copyPath')}
            </Menu.Item>
            <Menu.Item
              leftSection={<IconEraser size={15} />}
              disabled={chatCount === 0 || chatRunning}
              onClick={clearChat}
            >
              {t('bot.clearHistory')}
            </Menu.Item>
            <Menu.Divider />
            <Menu.Item color="red" leftSection={<IconTrash size={15} />} onClick={removeBot}>
              {t('bot.delete')}
            </Menu.Item>
          </Menu.Dropdown>
        </Menu>
      </div>
    </header>
  );
}
