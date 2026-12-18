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
        title: '梳理项目结构与入口',
        desc: '先弄清楚代码是怎么跑起来的',
        prompt: '先带我快速梳理这个项目的目录结构、入口文件和构建方式，并说明关键模块各自的职责。',
      },
      {
        icon: <IconTargetArrow size={17} />,
        title: '评估一个改动方案',
        desc: '动手前先判断风险与影响面',
        prompt: '我准备对项目做一次改动，想先听听你的判断：应该重点关注哪些风险、影响哪些文件？我的想法是：',
      },
      {
        icon: <IconBug size={17} />,
        title: '帮我排查一个报错',
        desc: '贴上报错信息，一起定位根因',
        prompt: '我遇到了一个报错，想请你结合项目代码帮我定位原因。报错信息是：',
      },
    ];
  }
  if (/内容|品牌|文案|写作/.test(role)) {
    return [
      {
        icon: <IconWriting size={17} />,
        title: '对齐品牌语气',
        desc: '从历史文案里提炼表达习惯',
        prompt: '读完项目里的品牌手册和历史文案后，帮我总结我们的语气特点、常用句式，以及应该避免的表达。',
      },
      {
        icon: <IconBulb size={17} />,
        title: '给我几版文案方向',
        desc: '先发散，再收敛到最合适的一版',
        prompt: '围绕当前项目的新品发布，给我 3 个不同的文案方向，每个方向用一句话概括思路并附一个示例。',
      },
      {
        icon: <IconSitemap size={17} />,
        title: '梳理品牌资料',
        desc: '快速了解手册与历史素材',
        prompt: '先带我快速梳理这个项目里的品牌资料：有哪些文档、各自解决什么问题、写新文案时应该优先参考哪些？',
      },
    ];
  }
  return [
    {
      icon: <IconSitemap size={17} />,
      title: '梳理项目结构',
      desc: '快速了解目录与关键资料',
      prompt: '先带我快速梳理这个项目的结构和关键资料，并告诉我每个目录或文件分别有什么用途。',
    },
    {
      icon: <IconTargetArrow size={17} />,
      title: '最值得验证的假设',
      desc: '回到访谈与资料里找答案',
      prompt: '结合项目里的资料，现在最值得验证的假设是什么？为什么？应该怎么用最小成本验证？',
    },
    {
      icon: <IconMessageCircle2 size={17} />,
      title: '判断一个需求值不值得做',
      desc: '结合项目目标给出取舍建议',
      prompt: '我有个新需求/想法，想请你结合项目现状判断是否值得做，并给出理由。具体是：',
    },
  ];
}

export function BotChatView({ bot, data }: { bot: Bot; data: AppData }) {
  const setAppData = useSetAppData();
  const drafts = useSelector(streamStore, (s) => s.drafts);
  const { attachments, addFromPicker, addFiles, remove, clear, setAttachments } = useAttachments();
  const [text, setText] = useState('');
  const profiles = enabledProfiles(data);
  const initialProfile = pickProfile(data, bot.modelId)?.id ?? profiles[0]?.id ?? '';
  const [profileId, setProfileId] = useState(initialProfile);
  const [pendingModelId, setPendingModelId] = useState<string | null>(null);
  const [pendingWeightId, setPendingWeightId] = useState<string | null>(null);

  useEffect(() => {
    setProfileId(initialProfile);
    setPendingModelId(null);
    setPendingWeightId(null);
    setText('');
    clear();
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

  const suggestions = suggestionsFor(bot);

  const emptyState = (
    <div className="bot-chat-empty" data-testid="bot-chat-empty">
      <div className="bot-chat-empty-mark">
        <BotAvatar avatar={bot.avatar} accentKey={bot.accent} size={64} radius={20} />
        <span className="bot-chat-empty-spark">
          <IconSparkles size={14} />
        </span>
      </div>
      <div className="eyebrow">BOT CHAT · {projectName}</div>
      <h2>和 {bot.name} 聊聊这个项目</h2>
      <p>
        {bot.role}。{bot.name} 把 <span className="code-inline">{shortenPath(bot.projectPath)}</span>{' '}
        当作长期记忆——可以一起查资料、做判断，或先把一件事聊清楚，再交给任务面板执行。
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
            placeholder={`给 ${bot.name} 发消息…`}
            autoFocus
            testId="bot-composer"
          />
        </div>
      </div>
    </div>
  );
}
