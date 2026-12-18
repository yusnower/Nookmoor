import { useCallback, useEffect, useState } from 'react';
import { useSelector } from '@tanstack/react-store';
import { useNavigate } from '@tanstack/react-router';
import { Modal, Select } from '@mantine/core';
import { notifications } from '@mantine/notifications';
import {
  IconCheck,
  IconFileText,
  IconFolder,
  IconFolderOpen,
  IconGitBranch,
  IconLoader2,
  IconRefresh,
  IconSparkles,
  IconX,
} from '@tabler/icons-react';
import type { AccentKey, Bot, ProjectInfo } from '../../types';
import { ACCENTS, ACCENT_KEYS, BOT_EMOJIS } from '../../lib/accents';
import { bridge } from '../../lib/bridge';
import { useAppData, useSetAppData } from '../../lib/appData';
import { cn, newId, nowIso, projectNameFromPath, shortenPath } from '../../lib/format';
import { uiActions, uiStore } from '../../lib/uiStore';
import { BotAvatar } from '../BotAvatar';

const DEFAULT_PROTOCOL = [
  '你是一位严谨、务实的项目协作者。当前本地项目目录是你在这个 Bot 中的长期记忆与工作区。',
  '',
  '执行规范：',
  '1. 先阅读项目里的 README.md 与 AGENTS.md，遵循其中的约定；',
  '2. 回答与判断要基于项目资料，不确定时明确说明假设；',
  '3. 执行任务时直接推进，必要时说明关键假设与取舍；',
  '4. 最终只交付简洁、可执行的结果与必要的下一步建议。',
].join('\n');

interface FormState {
  name: string;
  role: string;
  avatar: string;
  accent: AccentKey;
  projectPath: string;
  protocol: string;
  modelId: string;
}

export function BotFormModal() {
  const botModal = useSelector(uiStore, (s) => s.botModal);
  const { data } = useAppData();
  const setAppData = useSetAppData();
  const navigate = useNavigate();
  const editing = !!botModal.bot;

  const [form, setForm] = useState<FormState>({
    name: '',
    role: '',
    avatar: '🧭',
    accent: 'lime',
    projectPath: '',
    protocol: DEFAULT_PROTOCOL,
    modelId: '',
  });
  const [info, setInfo] = useState<ProjectInfo | null>(null);
  const [inspecting, setInspecting] = useState(false);
  const [inspectError, setInspectError] = useState<string | null>(null);
  const [touchedInspect, setTouchedInspect] = useState(false);
  const [errors, setErrors] = useState<Partial<Record<keyof FormState, string>>>({});
  const [saving, setSaving] = useState(false);
  const [showAgentsMd, setShowAgentsMd] = useState(false);

  const defaultModelId = (data?.settings.defaultModelId && data.profiles.some((p) => p.id === data.settings.defaultModelId)
    ? data.settings.defaultModelId
    : data?.profiles[0]?.id) ?? '';

  const inspect = useCallback(async (path: string) => {
    const trimmed = path.trim();
    if (!trimmed) {
      setInfo(null);
      setInspectError(null);
      return;
    }
    setInspecting(true);
    setInspectError(null);
    setTouchedInspect(true);
    try {
      const result = await bridge.inspectProject(trimmed);
      setInfo(result);
      if (!result.exists || !result.isDir) {
        setInspectError('目录不存在或不是文件夹，请检查路径');
      }
    } catch (error) {
      setInfo(null);
      setInspectError(error instanceof Error ? error.message : String(error));
    } finally {
      setInspecting(false);
    }
  }, []);

  useEffect(() => {
    if (!botModal.open) return;
    const bot = botModal.bot;
    setErrors({});
    setInspectError(null);
    setTouchedInspect(false);
    setShowAgentsMd(false);
    if (bot) {
      setForm({
        name: bot.name,
        role: bot.role,
        avatar: bot.avatar,
        accent: bot.accent,
        projectPath: bot.projectPath,
        protocol: bot.protocol,
        modelId: bot.modelId || defaultModelId,
      });
      setInfo(null);
      void inspect(bot.projectPath);
    } else {
      setForm({
        name: '',
        role: '',
        avatar: '🧭',
        accent: 'lime',
        projectPath: '',
        protocol: DEFAULT_PROTOCOL,
        modelId: defaultModelId,
      });
      setInfo(null);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [botModal.open, botModal.bot?.id]);

  const patch = (next: Partial<FormState>) => {
    setForm((prev) => ({ ...prev, ...next }));
    setErrors((prev) => {
      const copy = { ...prev };
      for (const key of Object.keys(next) as Array<keyof FormState>) delete copy[key];
      return copy;
    });
  };

  const chooseFolder = async () => {
    try {
      const picked = await bridge.pickFolder();
      if (!picked) return;
      patch({ projectPath: picked });
      void inspect(picked);
    } catch (error) {
      notifications.show({ title: '无法打开目录选择器', message: String(error), color: 'red' });
    }
  };

  const submit = async () => {
    const nextErrors: Partial<Record<keyof FormState, string>> = {};
    if (!form.name.trim()) nextErrors.name = '给 Bot 起一个名字';
    if (!form.projectPath.trim()) nextErrors.projectPath = '必须关联一个本地项目作为记忆';
    else if (touchedInspect && info && (!info.exists || !info.isDir)) {
      nextErrors.projectPath = '目录不存在或不是文件夹';
    }
    if (!form.modelId) nextErrors.modelId = '选择一个默认模型';
    if (Object.keys(nextErrors).length) {
      setErrors(nextErrors);
      return;
    }

    setSaving(true);
    try {
      let finalInfo = info;
      if (!finalInfo || finalInfo.path !== form.projectPath.trim()) {
        try {
          finalInfo = await bridge.inspectProject(form.projectPath.trim());
          setInfo(finalInfo);
        } catch (error) {
          setErrors((prev) => ({ ...prev, projectPath: error instanceof Error ? error.message : String(error) }));
          return;
        }
        if (!finalInfo.exists || !finalInfo.isDir) {
          setErrors((prev) => ({ ...prev, projectPath: '目录不存在或不是文件夹，请检查路径' }));
          return;
        }
      }

      const existing = botModal.bot;
      const now = nowIso();
      const bot: Bot = {
        id: existing?.id ?? newId('bot'),
        name: form.name.trim(),
        role: form.role.trim() || '项目协作 Bot',
        avatar: form.avatar || '🧭',
        accent: form.accent,
        projectPath: finalInfo.path || form.projectPath.trim(),
        protocol: form.protocol.trim(),
        modelId: form.modelId || defaultModelId,
        createdAt: existing?.createdAt ?? now,
        updatedAt: now,
      };
      const updated = await bridge.saveBot(bot);
      setAppData(updated);
      uiActions.closeBotModal();
      notifications.show({
        title: editing ? 'Bot 已更新' : `${bot.name} 已就绪`,
        message: editing ? '新的配置会在下一次对话或任务中生效。' : `已绑定本地项目 ${projectNameFromPath(bot.projectPath)}`,
        color: 'green',
      });
      if (!editing) {
        void navigate({ to: '/bots/$botId', params: { botId: bot.id }, search: { tab: 'chat' } });
      }
    } catch (error) {
      notifications.show({
        title: '保存 Bot 失败',
        message: error instanceof Error ? error.message : String(error),
        color: 'red',
      });
    } finally {
      setSaving(false);
    }
  };

  return (
    <Modal
      opened={botModal.open}
      onClose={() => uiActions.closeBotModal()}
      centered
      size={700}
      radius={24}
      withCloseButton={false}
      padding={0}
      overlayProps={{ blur: 4 }}
      zIndex={3000}
      transitionProps={{ transition: 'pop', duration: 180 }}
    >
      <div className="form-modal" data-testid="bot-modal">
        <header className="form-modal-head">
          <div className="form-modal-title-wrap">
            <span className="form-modal-icon">
              {editing ? (
                <BotAvatar avatar={form.avatar} accentKey={form.accent} size={40} radius={12} />
              ) : (
                <IconSparkles size={20} />
              )}
            </span>
            <div>
              <h2>{editing ? `编辑 ${botModal.bot?.name}` : '新建 Bot'}</h2>
              <p>{editing ? '调整身份、记忆目录与执行规范' : '让一个 Bot 绑定一个本地项目，项目就是它的长期记忆'}</p>
            </div>
          </div>
          <button type="button" className="icon-btn" onClick={() => uiActions.closeBotModal()} aria-label="关闭">
            <IconX size={19} />
          </button>
        </header>

        <div className="form-modal-body">
          <div className="field-grid two">
            <div>
              <label className="m-field-label" htmlFor="bot-name">
                Bot 名称 <span className="field-req">*</span>
              </label>
              <input
                id="bot-name"
                className={cn('m-input', errors.name && 'has-error')}
                value={form.name}
                onChange={(e) => patch({ name: e.target.value })}
                placeholder="例如：Atlas"
                autoFocus
                data-testid="bot-name-input"
              />
              {errors.name ? <div className="field-error">{errors.name}</div> : null}
            </div>
            <div>
              <label className="m-field-label" htmlFor="bot-role">
                角色定位
              </label>
              <input
                id="bot-role"
                className="m-input"
                value={form.role}
                onChange={(e) => patch({ role: e.target.value })}
                placeholder="例如：产品与用户研究搭档"
                data-testid="bot-role-input"
              />
            </div>
          </div>

          <div className="field-block">
            <div className="m-field-label">
              头像与色彩
              <span className="field-preview">
                <BotAvatar avatar={form.avatar} accentKey={form.accent} size={26} radius={8} />
              </span>
            </div>
            <div className="identity-picker">
              <div className="emoji-grid" role="radiogroup" aria-label="选择头像">
                {BOT_EMOJIS.map((emoji) => (
                  <button
                    key={emoji}
                    type="button"
                    role="radio"
                    aria-checked={form.avatar === emoji}
                    className={cn('emoji-option', form.avatar === emoji && 'active')}
                    onClick={() => patch({ avatar: emoji })}
                  >
                    {emoji}
                  </button>
                ))}
              </div>
              <div className="accent-row" role="radiogroup" aria-label="选择主题色">
                {ACCENT_KEYS.map((key) => {
                  const a = ACCENTS[key];
                  return (
                    <button
                      key={key}
                      type="button"
                      role="radio"
                      aria-checked={form.accent === key}
                      aria-label={a.label}
                      title={a.label}
                      className={cn('accent-dot-btn', form.accent === key && 'active')}
                      onClick={() => patch({ accent: key })}
                    >
                      <span style={{ background: a.bg, color: a.fg }}>
                        {form.accent === key ? <IconCheck size={13} stroke={2.6} /> : null}
                      </span>
                    </button>
                  );
                })}
              </div>
            </div>
          </div>

          <div className="field-block">
            <label className="m-field-label" htmlFor="bot-project">
              项目记忆目录 <span className="field-req">*</span>
              <span className="field-label-note">Bot 的会话、任务与文件操作都在此目录中进行</span>
            </label>
            <div className="path-input-row">
              <div className="m-input-wrap" style={{ flex: 1 }}>
                <span className="m-input-icon">
                  <IconFolder size={16} />
                </span>
                <input
                  id="bot-project"
                  className={cn('m-input has-icon', errors.projectPath && 'has-error')}
                  value={form.projectPath}
                  onChange={(e) => {
                    patch({ projectPath: e.target.value });
                    setTouchedInspect(false);
                  }}
                  onBlur={(e) => {
                    if (e.target.value.trim() && !info) void inspect(e.target.value);
                  }}
                  placeholder="~/Projects/my-project 或绝对路径"
                  data-testid="bot-project-input"
                />
              </div>
              <button type="button" className="btn btn-soft" onClick={() => void chooseFolder()}>
                <IconFolderOpen size={16} /> 选择目录
              </button>
              <button
                type="button"
                className="btn btn-soft btn-icon"
                onClick={() => void inspect(form.projectPath)}
                disabled={!form.projectPath.trim() || inspecting}
                aria-label="重新检测目录"
                title="重新检测目录"
              >
                {inspecting ? <IconLoader2 size={16} className="spin" /> : <IconRefresh size={16} />}
              </button>
            </div>
            {errors.projectPath ? <div className="field-error">{errors.projectPath}</div> : null}

            {inspectError ? <div className="project-inspect error">{inspectError}</div> : null}

            {info && info.exists && info.isDir && !inspectError ? (
              <div className="project-inspect" data-testid="project-inspect">
                <div className="project-inspect-main">
                  <span className="project-inspect-icon">
                    <IconFolder size={17} />
                  </span>
                  <div className="project-inspect-copy">
                    <strong>{info.name}</strong>
                    <span className="truncate" title={info.path}>
                      {shortenPath(info.path)}
                    </span>
                  </div>
                  <div className="project-inspect-badges">
                    {info.isGit ? (
                      <span className="pill pill-neutral">
                        <IconGitBranch size={12} />
                        {info.gitBranch || 'git'}
                      </span>
                    ) : null}
                    {info.hasAgentsMd ? (
                      <span className="pill pill-done">
                        <IconFileText size={12} /> AGENTS.md
                      </span>
                    ) : (
                      <span className="pill pill-neutral">无 AGENTS.md</span>
                    )}
                    {info.topEntries.length > 0 ? (
                      <span className="pill pill-neutral">{info.topEntries.length} 个条目</span>
                    ) : null}
                  </div>
                </div>
                {info.topEntries.length > 0 ? (
                  <div className="project-inspect-entries">
                    {info.topEntries.slice(0, 7).map((entry) => (
                      <span key={entry}>{entry}</span>
                    ))}
                  </div>
                ) : null}
                {info.hasAgentsMd && info.agentsMdExcerpt ? (
                  <div className="project-agents">
                    <button
                      type="button"
                      className="project-agents-toggle"
                      onClick={() => setShowAgentsMd((v) => !v)}
                    >
                      <IconFileText size={13} />
                      {showAgentsMd ? '收起 AGENTS.md 摘要' : '查看 AGENTS.md 摘要'}
                    </button>
                    {showAgentsMd ? <pre>{info.agentsMdExcerpt}</pre> : null}
                  </div>
                ) : info.readmeExcerpt && !info.hasAgentsMd ? (
                  <div className="project-readme">
                    <span>README</span> {info.readmeExcerpt}
                  </div>
                ) : null}
              </div>
            ) : null}
            {!info && !inspecting && !inspectError ? (
              <div className="m-field-hint">
                只支持本地文件夹。Nookmoor 会读取目录信息，但不会上传任何项目文件。
              </div>
            ) : null}
          </div>

          <div className="field-block">
            <label className="m-field-label" htmlFor="bot-protocol">
              执行规范
              <button type="button" className="link-btn" onClick={() => patch({ protocol: DEFAULT_PROTOCOL })}>
                恢复默认模板
              </button>
            </label>
            <textarea
              id="bot-protocol"
              className="m-input protocol-textarea"
              value={form.protocol}
              onChange={(e) => patch({ protocol: e.target.value })}
              rows={6}
              placeholder="描述这个 Bot 的角色、做事方式与交付偏好…"
              data-testid="bot-protocol-input"
            />
            <div className="m-field-hint">
              每次聊天或派发任务时，这段规范都会随消息一起交给 ACP Agent；任务面板中的卡片将严格按它执行并交付结果。
            </div>
          </div>

          <div className="field-block">
            <label className="m-field-label">
              默认模型
              <span className="field-label-note">通过 ACP 协议调用的 Agent 代理</span>
            </label>
            <Select
              className="nookmoor-select"
              data={(data?.profiles ?? []).map((p) => ({
                value: p.id,
                label: p.enabled ? p.name : `${p.name}（已停用）`,
              }))}
              value={form.modelId || null}
              onChange={(value) => patch({ modelId: value ?? '' })}
              placeholder="选择默认模型"
              checkIconPosition="right"
              allowDeselect={false}
              error={errors.modelId}
              data-testid="bot-model-select"
            />
          </div>
        </div>

        <footer className="form-modal-foot">
          <span className="form-modal-foot-note">
            {editing ? '修改项目目录不会迁移历史对话与任务。' : '创建后可以随时调整规范、头像与默认模型。'}
          </span>
          <div className="form-modal-foot-actions">
            <button type="button" className="btn btn-soft" onClick={() => uiActions.closeBotModal()} disabled={saving}>
              取消
            </button>
            <button type="button" className="btn btn-ink" onClick={() => void submit()} disabled={saving} data-testid="bot-save">
              {saving ? <IconLoader2 size={16} className="spin" /> : null}
              {editing ? '保存修改' : '创建 Bot'}
            </button>
          </div>
        </footer>
      </div>
    </Modal>
  );
}
