import { useMemo } from 'react';
import { Navigate } from '@tanstack/react-router';
import {
  IconCards,
  IconFolderBolt,
  IconPlus,
  IconShieldCheck,
  IconSparkles,
} from '@tabler/icons-react';
import { useAppData } from '../lib/appData';
import { uiActions } from '../lib/uiStore';
import { BrandMark } from '../components/BrandMark';

export function BotsIndexPage() {
  const { data } = useAppData();
  const bots = data?.bots ?? [];
  const target = useMemo(
    () => [...bots].sort((a, b) => new Date(b.updatedAt).getTime() - new Date(a.updatedAt).getTime())[0],
    [bots],
  );

  if (target) {
    return <Navigate to="/bots/$botId" params={{ botId: target.id }} search={{ tab: 'chat' }} replace />;
  }

  return (
    <div className="bots-welcome app-page">
      <div className="bots-welcome-hero">
        <div className="bots-welcome-copy">
          <div className="eyebrow">BOTS · PROJECT-BOUND AGENTS</div>
          <h1>
            为每个项目，养一只
            <br />
            记得上下文的 <em>Bot</em>。
          </h1>
          <p>
            Nookmoor 不直接调用大模型。每个 Bot 都绑定一个本地项目作为长期记忆，通过 ACP 协议调用你配置的 Agent
            代理——日常聊天用来查资料、做判断，任务面板把要执行的事变成一张只交付结果的卡片。
          </p>
          <div className="bots-welcome-actions">
            <button type="button" className="btn btn-ink btn-lg" onClick={() => uiActions.openBotModal()} data-testid="welcome-new-bot">
              <IconPlus size={18} /> 创建第一个 Bot
            </button>
            <span className="bots-welcome-hint">
              <BrandMark size={18} /> 本地项目即记忆，数据保存在你的电脑上
            </span>
          </div>
        </div>

        <div className="bots-welcome-art" aria-hidden="true">
          <div className="welcome-orb" />
          <div className="welcome-bot-card b1">
            <span className="welcome-bot-avatar lime">🧭</span>
            <div>
              <strong>Atlas</strong>
              <span>atlas-research</span>
            </div>
            <span className="welcome-bot-live" />
          </div>
          <div className="welcome-task-card">
            <div className="welcome-task-top">
              <span className="pill pill-done">已完成</span>
              <span className="welcome-task-dots">···</span>
            </div>
            <strong>梳理 AI 笔记的差异化机会</strong>
            <div className="welcome-task-lines">
              <span style={{ width: '92%' }} />
              <span style={{ width: '74%' }} />
              <span style={{ width: '84%' }} />
            </div>
            <div className="welcome-task-foot">
              <span className="welcome-avatar-stack">
                <i className="lime" />
                <i className="sky" />
              </span>
              <span>结果直接回到卡片</span>
            </div>
          </div>
          <div className="welcome-bot-card b2">
            <span className="welcome-bot-avatar sky">🛠️</span>
            <div>
              <strong>Forge</strong>
              <span>aurora-web</span>
            </div>
            <span className="pill pill-approval">待确认</span>
          </div>
        </div>
      </div>

      <div className="bots-welcome-features">
        <div className="welcome-feature">
          <span className="welcome-feature-icon lime">
            <IconFolderBolt size={20} />
          </span>
          <h3>项目就是记忆</h3>
          <p>每个 Bot 必须关联一个本地项目目录，聊天、任务与文件操作都围绕它展开。</p>
        </div>
        <div className="welcome-feature">
          <span className="welcome-feature-icon sky">
            <IconCards size={20} />
          </span>
          <h3>任务即卡片</h3>
          <p>派发出去的任务是一张独立会话卡片：只关心结果，权限请求与异常也都在卡片内解决。</p>
        </div>
        <div className="welcome-feature">
          <span className="welcome-feature-icon coral">
            <IconShieldCheck size={20} />
          </span>
          <h3>全程 ACP 协议</h3>
          <p>模型能力全部来自 ACP Agent 代理，可为每个模型配置命令、环境变量与网络代理。</p>
        </div>
      </div>
      <div className="bots-welcome-foot">
        <IconSparkles size={14} /> 所有数据仅保存在本机 · 通过 Agent Client Protocol 与代理通信
      </div>
    </div>
  );
}
