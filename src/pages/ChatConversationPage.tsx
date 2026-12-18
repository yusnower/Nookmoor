import { useEffect, useRef, useState } from 'react';
import { useSelector } from '@tanstack/react-store';
import { useNavigate, useRouterState } from '@tanstack/react-router';
import { Menu, Tooltip } from '@mantine/core';
import { notifications } from '@mantine/notifications';
import {
  IconArrowLeft,
  IconCheck,
  IconDots,
  IconMessage2,
  IconPencil,
  IconPlus,
  IconTrash,
  IconX,
} from '@tabler/icons-react';
import { bridge } from '../lib/bridge';
import { enabledProfiles, pickProfile, useAppData, useSetAppData } from '../lib/appData';
import {
  clearDraft,
  markDraftCancelling,
  primeDraft,
  streamKey,
  streamStore,
} from '../lib/streamStore';
import { useAttachments } from '../lib/useAttachments';
import { useModelPicker } from '../lib/useModelPicker';
import { accent } from '../lib/accents';
import { cn, formatRelativeTime, truncate } from '../lib/format';
import { uiActions } from '../lib/uiStore';
import { ChatThread } from '../components/chat/ChatThread';
import { Composer } from '../components/chat/Composer';

export function ChatConversationPage() {
  const pathname = useRouterState({ select: (s) => s.location.pathname });
  const conversationId = decodeURIComponent(pathname.split('/').filter(Boolean)[1] ?? '');
  const navigate = useNavigate();
  const { data } = useAppData();
  const setAppData = useSetAppData();
  const drafts = useSelector(streamStore, (s) => s.drafts);
  const { attachments, addFromPicker, addFiles, remove, clear, setAttachments } = useAttachments();

  const conversation = data?.conversations.find((c) => c.id === conversationId);
  const profiles = enabledProfiles(data);
  const resolvedProfile = pickProfile(data, conversation?.modelId);
  const initialProfileId = resolvedProfile?.id ?? profiles[0]?.id ?? '';

  const [text, setText] = useState('');
  const [profileId, setProfileId] = useState(initialProfileId);
  const [pendingModelId, setPendingModelId] = useState<string | null>(null);
  const [pendingWeightId, setPendingWeightId] = useState<string | null>(null);
  const [editingTitle, setEditingTitle] = useState(false);
  const [titleDraft, setTitleDraft] = useState(conversation?.title ?? '');
  const titleInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    setProfileId(initialProfileId);
    setPendingModelId(null);
    setPendingWeightId(null);
    setText('');
    clear();
    setEditingTitle(false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [conversationId]);

  useEffect(() => {
    if (conversation) setTitleDraft(conversation.title);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [conversation?.title]);

  useEffect(() => {
    if (editingTitle) {
      const id = window.setTimeout(() => {
        titleInputRef.current?.focus();
        titleInputRef.current?.select();
      }, 20);
      return () => window.clearTimeout(id);
    }
  }, [editingTitle]);

  const target = { kind: 'conversation' as const, id: conversationId };
  const draft = drafts[streamKey(target)];
  const running = !!draft?.running;
  const selectedProfile = pickProfile(data, profileId);
  const selectedAccent = accent(selectedProfile?.accent ?? 'ink');
  const picker = useModelPicker({
    profiles,
    profileId,
    setProfileId,
    pendingModelId,
    setPendingModelId,
    pendingWeightId,
    setPendingWeightId,
    persistedMeta: conversation?.meta ?? null,
    persistedProfileId: conversation?.modelId ?? null,
    draft,
  });

  if (!data || !conversation) {
    return (
      <div className="chat-missing app-page">
        <div className="bot-missing-art">
          <IconMessage2 size={26} />
        </div>
        <h2>这段对话不存在</h2>
        <p>它可能已经被删除，或者还没有开始。</p>
        <button type="button" className="btn btn-ink" onClick={() => void navigate({ to: '/chat' })}>
          <IconArrowLeft size={16} /> 开始新对话
        </button>
      </div>
    );
  }

  const messages = conversation.messages;

  const send = async () => {
    if ((!text.trim() && attachments.length === 0) || !profileId) return;
    const wasRunning = running;
    const outgoingText = text;
    const outgoingAttachments = [...attachments];
    const overrides = picker.configOverrides;
    setText('');
    clear();
    if (!wasRunning) primeDraft(target, undefined, selectedProfile?.name ?? null);
    try {
      const next = await bridge.sendMessage(conversation.id, profileId, outgoingText, outgoingAttachments, overrides);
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

  const commitTitle = async () => {
    setEditingTitle(false);
    const nextTitle = titleDraft.trim();
    if (!nextTitle || nextTitle === conversation.title) {
      setTitleDraft(conversation.title);
      return;
    }
    try {
      const next = await bridge.updateConversation(conversation.id, { title: nextTitle });
      setAppData(next);
    } catch (error) {
      setTitleDraft(conversation.title);
      notifications.show({ title: '重命名失败', message: String(error), color: 'red' });
    }
  };

  const removeConversation = () => {
    uiActions.confirm({
      title: '删除这段对话？',
      message: `「${truncate(conversation.title, 28)}」的全部消息会被移除，且无法恢复。`,
      confirmLabel: '删除对话',
      tone: 'danger',
      onConfirm: async () => {
        try {
          const next = await bridge.deleteConversation(conversation.id);
          clearDraft(target);
          setAppData(next);
          notifications.show({ title: '对话已删除', message: '已返回对话首页。', color: 'green' });
          void navigate({ to: '/chat' });
        } catch (error) {
          notifications.show({ title: '删除对话失败', message: String(error), color: 'red' });
        }
      },
    });
  };

  return (
    <div className="chat-conv-page app-page" data-testid="chat-conversation">
      <header className="chat-conv-head">
        <div className="chat-conv-head-main">
          {editingTitle ? (
            <div className="chat-title-edit">
              <input
                ref={titleInputRef}
                className="chat-title-input"
                value={titleDraft}
                onChange={(e) => setTitleDraft(e.target.value)}
                onBlur={() => void commitTitle()}
                onKeyDown={(e) => {
                  if (e.key === 'Escape') {
                    setTitleDraft(conversation.title);
                    setEditingTitle(false);
                  }
                }}
                maxLength={80}
                aria-label="对话标题"
              />
              <Tooltip label="保存标题" withArrow={false} offset={6}>
                <button
                  type="button"
                  className="icon-btn sm"
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => void commitTitle()}
                  aria-label="保存标题"
                >
                  <IconCheck size={15} />
                </button>
              </Tooltip>
              <button
                type="button"
                className="icon-btn sm"
                onMouseDown={(e) => e.preventDefault()}
                onClick={() => {
                  setTitleDraft(conversation.title);
                  setEditingTitle(false);
                }}
                aria-label="取消重命名"
              >
                <IconX size={14} />
              </button>
            </div>
          ) : (
            <button
              type="button"
              className="chat-conv-title"
              onClick={() => setEditingTitle(true)}
              title="点击重命名"
              data-testid="chat-title"
            >
              <span className="truncate">{conversation.title || '新对话'}</span>
              <IconPencil size={13} />
            </button>
          )}
          <div className="chat-conv-meta">
            <span className="chat-conv-agent">
              <span className="composer-chip-dot" style={{ background: selectedAccent.solid }} />
              {selectedProfile?.name ?? 'ACP Agent'}
            </span>
            <span className="dot-sep" />
            <span>{messages.length} 条消息</span>
            <span className="dot-sep" />
            <span>更新于 {formatRelativeTime(conversation.updatedAt)}</span>
          </div>
        </div>

        <div className="chat-conv-actions">
          <button
            type="button"
            className="btn btn-soft btn-sm"
            onClick={() => void navigate({ to: '/chat' })}
            data-testid="chat-new"
          >
            <IconPlus size={15} /> 新对话
          </button>
          <Menu position="bottom-end" offset={6} withinPortal transitionProps={{ transition: 'pop', duration: 120 }}>
            <Menu.Target>
              <button type="button" className="icon-btn" aria-label="对话操作">
                <IconDots size={18} />
              </button>
            </Menu.Target>
            <Menu.Dropdown>
              <Menu.Item leftSection={<IconPencil size={15} />} onClick={() => setEditingTitle(true)}>
                重命名
              </Menu.Item>
              <Menu.Item color="red" leftSection={<IconTrash size={15} />} onClick={removeConversation}>
                删除对话
              </Menu.Item>
            </Menu.Dropdown>
          </Menu>
        </div>
      </header>

      <ChatThread
        className="chat-conv-thread"
        messages={messages}
        draft={draft}
        agentAccent={selectedProfile?.accent ?? 'ink'}
        target={target}
        basePath={conversation.cwd ?? null}
        onAnswerPermission={(t, requestId, optionId) => bridge.answerPermission(t, requestId, optionId)}
        emptyState={
          <div className={cn('chat-conv-empty')}>
            <span className="chat-conv-empty-icon" style={{ background: selectedAccent.bg, color: selectedAccent.fg }}>
              <IconMessage2 size={22} />
            </span>
            <h3>这段对话还没有消息</h3>
            <p>在下方输入你的第一个问题，或者把文件拖进输入框。</p>
          </div>
        }
      />

      <div className="chat-conv-composer-wrap">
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
          placeholder="继续对话…"
          autoFocus
          testId="chat-composer"
        />
      </div>
    </div>
  );
}
