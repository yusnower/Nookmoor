import { t, useI18n, Trans, defaultRole, errorMessage } from '../../lib/i18n';
import { useEffect, useState, type ReactNode } from 'react';
import { useSelector } from '@tanstack/react-store';
import { notifications } from '@mantine/notifications';
import {
  IconArrowUpRight,
  IconBulb,
  IconBug,
  IconMessageCircle2,
  IconSitemap,
  IconSparkles,
  IconTargetArrow,
  IconWriting,
} from '@tabler/icons-react';
import type { AppData, Bot } from '../../types';
import { bridge } from '../../lib/bridge';
import { enabledProfiles, pickProfile, useSetAppData } from '../../lib/appData';
import {
  clearDraft,
  markDraftCancelling,
  primeDraft,
  streamKey,
  streamStore,
} from '../../lib/streamStore';
import { useModelPicker } from '../../lib/useModelPicker';
import { projectNameFromPath, shortenPath } from '../../lib/format';
import { useAttachments } from '../../lib/useAttachments';
import { BotAvatar } from '../BotAvatar';
import { ChatThread } from '../chat/ChatThread';
import { Composer } from '../chat/Composer';

interface Suggestion {
  icon: ReactNode;
  title: string;
  desc: string;
  prompt: string;
}

function suggestionsFor(bot: Bot): Suggestion[] {
  const role = bot.role;
  if (/前端|工程|代码|开发/.test(role)) {
    return [
      {
        icon: <IconSitemap size={17} />,
        title: t('prompt.codeTitle'),
        desc: t('prompt.codeDesc'),
        prompt: t('prompt.code'),
      },
      {
        icon: <IconTargetArrow size={17} />,
        title: t('prompt.planTitle'),
        desc: t('prompt.planDesc'),
        prompt: t('prompt.plan'),
      },
      {
        icon: <IconBug size={17} />,
        title: t('prompt.errorTitle'),
        desc: t('prompt.errorDesc'),
        prompt: t('prompt.error'),
      },
    ];
  }
  if (/内容|品牌|文案|写作/.test(role)) {
    return [
      {
        icon: <IconWriting size={17} />,
        title: t('prompt.toneTitle'),
        desc: t('prompt.toneDesc'),
        prompt: t('prompt.tone'),
      },
      {
        icon: <IconBulb size={17} />,
        title: t('prompt.copyTitle'),
        desc: t('prompt.copyDesc'),
        prompt: t('prompt.copy'),
      },
      {
        icon: <IconSitemap size={17} />,
        title: t('prompt.brandTitle'),
        desc: t('prompt.brandDesc'),
        prompt: t('prompt.brand'),
      },
    ];
  }
  return [
    {
      icon: <IconSitemap size={17} />,
      title: t('prompt.projectTitle'),
      desc: t('prompt.projectDesc'),
      prompt: t('prompt.project'),
    },
    {
      icon: <IconTargetArrow size={17} />,
      title: t('prompt.hypothesisTitle'),
      desc: t('prompt.hypothesisDesc'),
      prompt: t('prompt.hypothesis'),
    },
    {
      icon: <IconMessageCircle2 size={17} />,
      title: t('prompt.ideaTitle'),
      desc: t('prompt.ideaDesc'),
      prompt: t('prompt.idea'),
    },
  ];
}

export function BotChatView({ bot, data }: { bot: Bot; data: AppData }) {
  const { t } = useI18n();
  const setAppData = useSetAppData();
  const drafts = useSelector(streamStore, (s) => s.drafts);
  const { text, setText, attachments, addFromPicker, addFiles, remove, clear, setAttachments } = useAttachments(`bot:${bot.id}`);
  const profiles = enabledProfiles(data);
  const initialProfile = pickProfile(data, bot.modelId)?.id ?? profiles[0]?.id ?? '';
  const [profileId, setProfileId] = useState(initialProfile);
  const [pendingModelId, setPendingModelId] = useState<string | null>(null);
  const [pendingWeightId, setPendingWeightId] = useState<string | null>(null);

  useEffect(() => {
    setProfileId(initialProfile);
    setPendingModelId(null);
    setPendingWeightId(null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [bot.id]);

  const thread = data.botChats[bot.id];
  const messages = thread?.messages ?? [];
  const target = { kind: 'bot_chat' as const, id: bot.id };
  const draft = drafts[streamKey(target)];
  const running = !!draft?.running;
  const modelProfile = pickProfile(data, profileId);
  const projectName = projectNameFromPath(bot.projectPath);
  const picker = useModelPicker({
    profiles,
    profileId,
    setProfileId,
    pendingModelId,
    setPendingModelId,
    pendingWeightId,
    setPendingWeightId,
    persistedMeta: thread?.meta ?? null,
    persistedProfileId: bot.modelId,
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
    if (!wasRunning) primeDraft(target, undefined, modelProfile?.name ?? null);
    try {
      const next = await bridge.sendBotMessage(bot.id, outgoingText, outgoingAttachments, profileId, overrides);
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

  const suggestions = suggestionsFor(bot);

  const emptyState = (
    <div className="bot-chat-empty" data-testid="bot-chat-empty">
      <div className="bot-chat-empty-mark">
        <BotAvatar avatar={bot.avatar} accentKey={bot.accent} size={64} radius={20} />
        <span className="bot-chat-empty-spark">
          <IconSparkles size={14} />
        </span>
      </div>
      <div className="eyebrow">{t('botChat.eyebrow', { project: projectName })}</div>
      <h2>{t('botChat.heading', { name: bot.name })}</h2>
      <p>
        <Trans id="botChat.intro" values={{
          role: defaultRole(bot),
          name: bot.name,
          path: <span className="code-inline">{shortenPath(bot.projectPath)}</span>,
        }} />
      </p>
      <div className="bot-suggestions">
        {suggestions.map((s) => (
          <button
            key={s.title}
            type="button"
            className="bot-suggestion"
            onClick={() => setText(s.prompt)}
            data-testid="bot-suggestion"
          >
            <span className="bot-suggestion-icon">{s.icon}</span>
            <span className="bot-suggestion-copy">
              <strong>{s.title}</strong>
              <small>{s.desc}</small>
            </span>
            <IconArrowUpRight size={15} className="bot-suggestion-arrow" />
          </button>
        ))}
      </div>
    </div>
  );

  return (
    <div className="bot-chat-view">
      <div className="bot-chat-sheet">
        <ChatThread
          messages={messages}
          draft={draft}
          bot={bot}
          target={target}
          basePath={bot.projectPath}
          onAnswerPermission={(t, requestId, optionId) => bridge.answerPermission(t, requestId, optionId)}
          emptyState={emptyState}
          className="bot-chat-thread"
        />
        <div className="bot-chat-composer">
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
            placeholder={t('botChat.placeholder', { name: bot.name })}
            autoFocus
            testId="bot-composer"
          />
        </div>
      </div>
    </div>
  );
}
