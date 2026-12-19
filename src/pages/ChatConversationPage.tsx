import { discardInput } from '../lib/useComposerInput';
import { useI18n, errorMessage } from '../lib/i18n';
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
  const { t } = useI18n();
  const pathname = useRouterState({ select: (s) => s.location.pathname });
  const conversationId = decodeURIComponent(pathname.split('/').filter(Boolean)[1] ?? '');
  const navigate = useNavigate();
  const { data } = useAppData();
  const setAppData = useSetAppData();
  const drafts = useSelector(streamStore, (s) => s.drafts);
  const { text, setText, attachments, addFromPicker, addFiles, remove, clear, setAttachments } = useAttachments(`chat:${conversationId}`);

  const conversation = data?.conversations.find((c) => c.id === conversationId);
  const profiles = enabledProfiles(data);
  const resolvedProfile = pickProfile(data, conversation?.modelId);
  const initialProfileId = resolvedProfile?.id ?? profiles[0]?.id ?? '';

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
        <h2>{t('chat.notFound')}</h2>
        <p>{t('chat.missing')}</p>
        <button type="button" className="btn btn-ink" onClick={() => void navigate({ to: '/chat' })}>
          <IconArrowLeft size={16} /> {t('chat.start')}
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
      notifications.show({ title: t('chat.renameFailed'), message: errorMessage(error), color: 'red' });
    }
  };

  const removeConversation = () => {
    uiActions.confirm({
      title: () => t('chat.deleteQuestion'),
      message: () => t('chat.deleteWarning', { title: truncate(conversation.title, 28) }),
      confirmLabel: () => t('chat.delete'),
      tone: 'danger',
      onConfirm: async () => {
        try {
          const next = await bridge.deleteConversation(conversation.id);
          discardInput(`chat:${conversation.id}`);
          clearDraft(target);
          setAppData(next);
          notifications.show({ title: t('chat.deleted'), message: t('chat.returned'), color: 'green' });
          void navigate({ to: '/chat' });
        } catch (error) {
          notifications.show({ title: t('chat.deleteFailed'), message: errorMessage(error), color: 'red' });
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
                  if (e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229) return;
                  if (e.key === 'Escape') {
                    setTitleDraft(conversation.title);
                    setEditingTitle(false);
                  }
                }}
                maxLength={80}
                aria-label={t('chat.title')}
              />
              <Tooltip label={t('chat.saveTitle')} withArrow={false} offset={6}>
                <button
                  type="button"
                  className="icon-btn sm"
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => void commitTitle()}
                  aria-label={t('chat.saveTitle')}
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
                aria-label={t('chat.cancelRename')}
              >
                <IconX size={14} />
              </button>
            </div>
          ) : (
            <button
              type="button"
              className="chat-conv-title"
              onClick={() => setEditingTitle(true)}
              title={t('chat.clickRename')}
              data-testid="chat-title"
            >
              <span className="truncate">{conversation.title || t('nav.newChat')}</span>
              <IconPencil size={13} />
            </button>
          )}
          <div className="chat-conv-meta">
            <span className="chat-conv-agent">
              <span className="composer-chip-dot" style={{ background: selectedAccent.solid }} />
              {selectedProfile?.name ?? 'ACP Agent'}
            </span>
            <span className="dot-sep" />
            <span>{t('chat.messageCount', { count: messages.length })}</span>
            <span className="dot-sep" />
            <span>{t('settings.updated', { time: formatRelativeTime(conversation.updatedAt) })}</span>
          </div>
        </div>

        <div className="chat-conv-actions">
          <button
            type="button"
            className="btn btn-soft btn-sm"
            onClick={() => void navigate({ to: '/chat' })}
            data-testid="chat-new"
          >
            <IconPlus size={15} /> {t('nav.newChat')}
          </button>
          <Menu position="bottom-end" offset={6} withinPortal transitionProps={{ transition: 'pop', duration: 120 }}>
            <Menu.Target>
              <button type="button" className="icon-btn" aria-label={t('chat.actions')}>
                <IconDots size={18} />
              </button>
            </Menu.Target>
            <Menu.Dropdown>
              <Menu.Item leftSection={<IconPencil size={15} />} onClick={() => setEditingTitle(true)}>
                {t('chat.rename')}
              </Menu.Item>
              <Menu.Item color="red" leftSection={<IconTrash size={15} />} onClick={removeConversation}>
                {t('chat.delete')}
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
            <h3>{t('chat.noMessages')}</h3>
            <p>{t('chat.askFirst')}</p>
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
          placeholder={t('chat.continue')}
          autoFocus
          testId="chat-composer"
        />
      </div>
    </div>
  );
}
