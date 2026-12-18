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
    title: '打磨一段表达',
    desc: '把周报改得简洁有重点',
    prompt:
      '帮我把这段周报改写得更简洁、更有重点：本周我主要负责了首页改版，和设计同学对齐了三轮方案，最后完成了开发并上线，另外还顺手修了两个线上小问题。',
  },
  {
    icon: <IconScale size={18} />,
    title: '比较两个技术方案',
    desc: 'Tauri 2 vs Electron',
    prompt:
      '我们在做一个桌面端 Agent 工作台，Tauri 2 和 Electron 该怎么选？主要诉求是安装包小、内存占用低，并且需要能启动本地的 CLI Agent 进程。',
  },
  {
    icon: <IconBug size={18} />,
    title: '解释一个报错',
    desc: '先定位，再给修复方向',
    prompt: '上线后偶发一个报错：TypeError: Cannot read properties of undefined (reading \'map\')。应该怎么排查？',
  },
  {
    icon: <IconChecklist size={18} />,
    title: '整理一份会议纪要',
    desc: '把零散记录变成清晰结论',
    prompt:
      '帮我把一段会议记录整理成纪要，突出结论、负责人和截止时间。会议记录是：本周确认首页改版进入开发，设计周三前交付终稿；接口联调由后端负责，下周一前完成。',
  },
];

export function ChatLandingPage() {
  const { data } = useAppData();
  const setAppData = useSetAppData();
  const navigate = useNavigate();
  const { attachments, addFromPicker, addFiles, remove, clear, setAttachments } = useAttachments();
  const [text, setText] = useState('');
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
        title: '无法发送消息',
        message: error instanceof Error ? error.message : String(error),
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
          <span className="eyebrow">对话</span>
          <span className="dot-sep" />
          <span>通用 ACP Chat</span>
        </div>
        <button
          type="button"
          className="btn btn-soft btn-sm"
          onClick={() => void navigate({ to: '/settings', search: { tab: 'models' } })}
        >
          <IconAdjustmentsHorizontal size={15} /> 模型与代理
        </button>
      </div>

      <div className="chat-landing-scroll">
        <div className="chat-landing">
          <div className="chat-landing-badge">
            <IconSparkles size={14} /> ACP NATIVE CHAT
          </div>
          <h1>
            有什么可以帮你的？
            <br />
            <em>think it through.</em>
          </h1>
          <p className="chat-landing-lead">
            直接与你配置的 Agent 代理对话。添加附件、选择模型，答案会像普通聊天一样自然出现——不绑定任何项目目录。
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
              placeholder="问点什么，或者把文件拖进来…"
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
              <IconPaperclip size={13} /> 支持图片与文本附件
            </span>
            <span className="dot-sep" />
            <span>
              <IconShieldCheck size={13} /> 模型能力通过 ACP 协议由本地代理提供
            </span>
            <span className="dot-sep" />
            <span>对话记录仅保存在本机</span>
          </div>
        </div>
      </div>
    </div>
  );
}
