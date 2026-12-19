import { t, useI18n, errorMessage } from '../lib/i18n';
import { useState } from 'react';
import { useNavigate } from '@tanstack/react-router';
import { notifications } from '@mantine/notifications';
import {
  IconAdjustmentsHorizontal,
  IconBug,
  IconChecklist,
  IconPaperclip,
  IconPencil,
  IconScale,
  IconShieldCheck,
  IconSparkles,
} from '@tabler/icons-react';
import type { ReactNode } from 'react';
import { bridge } from '../lib/bridge';
import { enabledProfiles, pickProfile, useAppData, useSetAppData } from '../lib/appData';
import { clearDraft, primeDraft } from '../lib/streamStore';
import { useAttachments } from '../lib/useAttachments';
import { useModelPicker } from '../lib/useModelPicker';
import { Composer } from '../components/chat/Composer';

interface ChatSuggestion {
  icon: ReactNode;
  title: string;
  desc: string;
  prompt: string;
}

const SUGGESTIONS: ChatSuggestion[] = [
  {
    icon: <IconPencil size={18} />,
    get title() { return t('idea.polishTitle'); },
    get desc() { return t('idea.polishDesc'); },
    get prompt() { return t('idea.polish'); },
  },
  {
    icon: <IconScale size={18} />,
    get title() { return t('idea.compareTitle'); },
    desc: 'Tauri 2 vs Electron',
    get prompt() { return t('idea.compare'); },
  },
  {
    icon: <IconBug size={18} />,
    get title() { return t('idea.errorTitle'); },
    get desc() { return t('idea.errorDesc'); },
    get prompt() { return t('idea.error'); },
  },
  {
    icon: <IconChecklist size={18} />,
    get title() { return t('idea.notesTitle'); },
    get desc() { return t('idea.notesDesc'); },
    get prompt() { return t('idea.notes'); },
  },
];

export function ChatLandingPage() {
  const { t } = useI18n();
  const { data } = useAppData();
  const setAppData = useSetAppData();
  const navigate = useNavigate();
  const { text, setText, attachments, addFromPicker, addFiles, remove, clear, setAttachments } = useAttachments('new-chat');
  const [sending, setSending] = useState(false);
  const profiles = enabledProfiles(data);
  const defaultProfileId = pickProfile(data, data?.settings.defaultModelId)?.id ?? profiles[0]?.id ?? '';
  const [profileId, setProfileId] = useState(defaultProfileId);
  const [pendingModelId, setPendingModelId] = useState<string | null>(null);
  const [pendingWeightId, setPendingWeightId] = useState<string | null>(null);
  const picker = useModelPicker({
    profiles,
    profileId,
    setProfileId,
    pendingModelId,
    setPendingModelId,
    pendingWeightId,
    setPendingWeightId,
    persistedMeta: null,
    persistedProfileId: profileId,
  });

  const send = async () => {
    if (sending || (!text.trim() && attachments.length === 0) || !profileId) return;
    const outgoingText = text;
    const outgoingAttachments = [...attachments];
    const profile = pickProfile(data, profileId);
    if (!profile) return;
    const overrides = picker.configOverrides;
    setSending(true);
    let createdId: string | null = null;
    try {
      const created = await bridge.createConversation(profile.id);
      createdId = created.id;
      setAppData(created.data);
      const target = { kind: 'conversation' as const, id: created.id };
      primeDraft(target, undefined, profile.name);
      try {
        const next = await bridge.sendMessage(created.id, profile.id, outgoingText, outgoingAttachments, overrides);
        setAppData(next);
        setText('');
        clear();
        void navigate({ to: '/chat/$conversationId', params: { conversationId: created.id } });
      } catch (error) {
        clearDraft(target);
        const cleaned = await bridge.deleteConversation(created.id).catch(() => null);
        if (cleaned) setAppData(cleaned);
        throw error;
      }
    } catch (error) {
      if (createdId) {
        setText(outgoingText);
        setAttachments(outgoingAttachments);
      }
      notifications.show({
        title: t('chat.sendError'),
        message: errorMessage(error),
        color: 'red',
      });
    } finally {
      setSending(false);
    }
  };

  return (
    <div className="chat-landing-page app-page" data-testid="chat-landing">
      <div className="chat-page-top">
        <div className="chat-page-top-title">
          <span className="eyebrow">{t('nav.chats')}</span>
          <span className="dot-sep" />
          <span>{t('chat.general')}</span>
        </div>
        <button
          type="button"
          className="btn btn-soft btn-sm"
          onClick={() => void navigate({ to: '/settings', search: { tab: 'models' } })}
        >
          <IconAdjustmentsHorizontal size={15} /> {t('settings.models')}
        </button>
      </div>

      <div className="chat-landing-scroll">
        <div className="chat-landing">
          <div className="chat-landing-badge">
            <IconSparkles size={14} /> {t('chat.badge')}
          </div>
          <h1>
            {t('chat.welcome')}
            <br />
            <em>{t('chat.tagline')}</em>
          </h1>
          <p className="chat-landing-lead">
            {t('chat.lead')}
          </p>

          <div className="chat-landing-composer">
            <Composer
              value={text}
              onChange={setText}
              onSend={() => void send()}
              running={false}
              disabled={sending}
              attachments={attachments}
              onAddAttachments={() => void addFromPicker()}
              onRemoveAttachment={remove}
              onDropFiles={(files) => void addFiles(files)}
              profiles={profiles}
              profileId={profileId}
              profileQuotas={data?.profileQuotas}
              modelId={picker.currentModelId}
              weightId={picker.currentWeightId}
              meta={picker.meta}
              preparing={picker.preparing}
              onSelectModel={picker.selectModel}
              onSelectWeight={picker.selectWeight}
              onPrepareProfile={(id) => void picker.prepareProfile(id)}
              placeholder={t('chat.ask')}
              autoFocus
              size="hero"
              testId="landing-composer"
            />
          </div>

          <div className="chat-suggestions">
            {SUGGESTIONS.map((item) => (
              <button
                key={item.title}
                type="button"
                className="chat-suggestion-card"
                onClick={() => setText(item.prompt)}
                data-testid="chat-suggestion"
              >
                <span className="chat-suggestion-icon">{item.icon}</span>
                <span className="chat-suggestion-copy">
                  <strong>{item.title}</strong>
                  <small>{item.desc}</small>
                </span>
              </button>
            ))}
          </div>

          <div className="chat-landing-foot">
            <span>
              <IconPaperclip size={13} /> {t('chat.support')}
            </span>
            <span className="dot-sep" />
            <span>
              <IconShieldCheck size={13} /> {t('chat.local')}
            </span>
            <span className="dot-sep" />
            <span>{t('chat.private')}</span>
          </div>
        </div>
      </div>
    </div>
  );
}
