import { useEffect, useState } from 'react';
import { useSelector } from '@tanstack/react-store';
import { Modal, Switch } from '@mantine/core';
import { notifications } from '@mantine/notifications';
import {
  IconAlertTriangle,
  IconCheck,
  IconCircleCheck,
  IconLoader2,
  IconPlus,
  IconShieldCheck,
  IconTrash,
  IconX,
} from '@tabler/icons-react';
import type { AccentKey, AgentProfile, AgentTestResult } from '../../types';
import { ACCENTS, ACCENT_KEYS } from '../../lib/accents';
import { bridge } from '../../lib/bridge';
import { DEFAULT_MAX_CONCURRENT, profileMaxConcurrent, useAppData, useSetAppData } from '../../lib/appData';
import { cn, formatDuration, newId, nowIso } from '../../lib/format';
import { uiActions, uiStore } from '../../lib/uiStore';

interface Preset {
  key: string;
  label: string;
  name: string;
  description: string;
  command: string;
  args: string[];
  accent: AccentKey;
}

export const MODEL_PRESETS: Preset[] = [
  {
    key: 'opencode',
    label: 'OpenCode',
    name: 'OpenCode',
    description: '本地 OpenCode ACP 代理，适合代码理解、修改与项目级任务。',
    command: 'opencode',
    args: ['acp'],
    accent: 'sky',
  },
  {
    key: 'codex',
    label: 'Codex',
    name: 'Codex',
    description: '使用内置 Codex ACP 适配器驱动本机 Codex CLI（需已安装并登录 codex；需要网络代理时在下方填写）。',
    command: 'codex-acp',
    args: [],
    accent: 'lime',
  },
  {
    key: 'claude',
    label: 'Claude Code',
    name: 'Claude Code',
    description: '通过官方 ACP 适配器调用 Claude Code（首次启动会由 npx 自动下载适配器）。',
    command: 'npx',
    args: ['-y', '@agentclientprotocol/claude-agent-acp'],
    accent: 'coral',
  },
  {
    key: 'gemini',
    label: 'Gemini CLI',
    name: 'Gemini CLI',
    description: '使用 Gemini CLI 的原生 ACP 模式（gemini --acp）。',
    command: 'gemini',
    args: ['--acp'],
    accent: 'violet',
  },
  {
    key: 'kimi',
    label: 'Kimi',
    name: 'Kimi Code',
    description: '使用 Kimi Code 原生 ACP 模式（kimi acp，需已安装并登录 Kimi Code CLI）。',
    command: 'kimi',
    args: ['acp'],
    accent: 'teal',
  },
  {
    key: 'minimax',
    label: 'MiniMax',
    name: 'MiniMax Code',
    description: '使用 MiniMax Code 原生 ACP 模式（mcode acp，需已安装并登录 MiniMax Code）。',
    command: 'mcode',
    args: ['acp'],
    accent: 'rose',
  },
  {
    key: 'antigravity',
    label: '反重力',
    name: '反重力',
    description: '使用 Antigravity CLI 原生 ACP 模式（agy acp，需已安装并登录 Antigravity）。',
    command: 'agy',
    args: ['acp'],
    accent: 'ink',
  },
  {
    key: 'qwen',
    label: 'Qwen Code',
    name: 'Qwen Code',
    description: '使用 Qwen Code 的 ACP 模式（需已安装 qwen CLI 并完成登录）。',
    command: 'qwen',
    args: ['--acp'],
    accent: 'amber',
  },
  {
    key: 'goose',
    label: 'Goose',
    name: 'Goose',
    description: '通过 goose acp 子命令连接本地 Goose 代理。',
    command: 'goose',
    args: ['acp'],
    accent: 'rose',
  },
];

interface EnvRow {
  key: string;
  value: string;
}

interface ProfileForm {
  name: string;
  description: string;
  command: string;
  argsText: string;
  env: EnvRow[];
  proxy: string;
  accent: AccentKey;
  enabled: boolean;
  maxConcurrent: string;
}

const EMPTY_FORM: ProfileForm = {
  name: '',
  description: '',
  command: '',
  argsText: '',
  env: [],
  proxy: '',
  accent: 'sky',
  enabled: true,
  maxConcurrent: String(DEFAULT_MAX_CONCURRENT),
};

export function ModelFormModal() {
  const modal = useSelector(uiStore, (s) => s.profileModal);
  const { data } = useAppData();
  const setAppData = useSetAppData();
  const editing = !!modal.profile;

  const [form, setForm] = useState<ProfileForm>(EMPTY_FORM);
  const [isDefault, setIsDefault] = useState(false);
  const [presetKey, setPresetKey] = useState<string | null>(null);
  const [errors, setErrors] = useState<{ name?: string; command?: string }>({});
  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState<AgentTestResult | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (!modal.open) return;
    setErrors({});
    setTestResult(null);
    setPresetKey(null);
    const profile = modal.profile;
    if (profile) {
      setForm({
        name: profile.name,
        description: profile.description,
        command: profile.command,
        argsText: profile.args.join('\n'),
        env: profile.env.map((e) => ({ ...e })),
        proxy: profile.proxy ?? '',
        accent: profile.accent,
        enabled: profile.enabled,
        maxConcurrent: String(profileMaxConcurrent(profile)),
      });
      setIsDefault(data?.settings.defaultModelId === profile.id);
    } else {
      setForm(EMPTY_FORM);
      setIsDefault(false);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [modal.open, modal.profile?.id]);

  const patch = (next: Partial<ProfileForm>) => {
    setForm((prev) => ({ ...prev, ...next }));
    setTestResult(null);
    if (next.name !== undefined) setErrors((e) => ({ ...e, name: undefined }));
    if (next.command !== undefined) setErrors((e) => ({ ...e, command: undefined }));
  };

  const applyPreset = (preset: Preset) => {
    setPresetKey(preset.key);
    setForm((prev) => ({
      ...prev,
      name: preset.name,
      description: preset.description,
      command: preset.command,
      argsText: preset.args.join('\n'),
      accent: preset.accent,
      enabled: true,
    }));
    setTestResult(null);
    setErrors({});
  };

  const buildProfile = (): AgentProfile => {
    const existing = modal.profile;
    const now = nowIso();
    return {
      id: existing?.id ?? newId('profile'),
      name: form.name.trim(),
      description: form.description.trim(),
      command: form.command.trim(),
      args: form.argsText
        .split('\n')
        .map((line) => line.trim())
        .filter(Boolean),
      env: form.env.map((e) => ({ key: e.key.trim(), value: e.value })).filter((e) => e.key),
      proxy: form.proxy.trim(),
      accent: form.accent,
      enabled: form.enabled,
      maxConcurrent: profileMaxConcurrent({ maxConcurrent: Number(form.maxConcurrent) }),
      createdAt: existing?.createdAt ?? now,
      updatedAt: now,
    };
  };

  const validate = (): boolean => {
    const next: { name?: string; command?: string } = {};
    if (!form.name.trim()) next.name = '填写一个便于识别的模型名称';
    if (!form.command.trim()) next.command = '填写 ACP 启动命令，例如 opencode 或 npx';
    setErrors(next);
    return Object.keys(next).length === 0;
  };

  const runTest = async () => {
    if (testing) return;
    if (!form.command.trim()) {
      setErrors((e) => ({ ...e, command: '先填写启动命令再测试连接' }));
      return;
    }
    setTesting(true);
    setTestResult(null);
    try {
      const result = await bridge.testProfile(buildProfile());
      setTestResult(result);
    } catch (error) {
      setTestResult({
        ok: false,
        durationMs: 0,
        error: error instanceof Error ? error.message : String(error),
      });
    } finally {
      setTesting(false);
    }
  };

  const save = async () => {
    if (saving || !validate()) return;
    setSaving(true);
    try {
      const profile = buildProfile();
      let next = await bridge.saveProfile(profile);
      const previousDefault = data?.settings.defaultModelId ?? null;
      let desiredDefault = previousDefault;
      if (isDefault) desiredDefault = profile.id;
      else if (previousDefault === profile.id) {
        const fallback = next.profiles.find((p) => p.id !== profile.id && p.enabled) ?? next.profiles.find((p) => p.id !== profile.id);
        desiredDefault = fallback?.id ?? null;
      }
      if (desiredDefault !== previousDefault) {
        next = await bridge.saveSettings({ ...next.settings, defaultModelId: desiredDefault });
      }
      setAppData(next);
      uiActions.closeProfileModal();
      notifications.show({
        title: editing ? '模型代理已更新' : `${profile.name} 已添加`,
        message: editing ? '新的启动配置会在下一次建立 ACP 会话时生效。' : '可以在对话或 Bot 设置中选择它了。',
        color: 'green',
      });
    } catch (error) {
      notifications.show({
        title: '保存模型失败',
        message: error instanceof Error ? error.message : String(error),
        color: 'red',
      });
    } finally {
      setSaving(false);
    }
  };

  const testCaps = testResult?.capabilities as
    | { loadSession?: boolean; promptCapabilities?: { image?: boolean; embeddedContext?: boolean } }
    | undefined;

  return (
    <Modal
      opened={modal.open}
      onClose={() => uiActions.closeProfileModal()}
      centered
      size={720}
      radius={24}
      withCloseButton={false}
      padding={0}
      overlayProps={{ blur: 4 }}
      zIndex={3000}
      transitionProps={{ transition: 'pop', duration: 180 }}
    >
      <div className="form-modal" data-testid="profile-modal">
        <header className="form-modal-head">
          <div className="form-modal-title-wrap">
            <span className="form-modal-icon">
              <IconShieldCheck size={21} />
            </span>
            <div>
              <h2>{editing ? `编辑 ${modal.profile?.name}` : '添加模型'}</h2>
              <p>每个模型都是一个通过 ACP 协议（stdio JSON-RPC）连接的本地 Agent 代理</p>
            </div>
          </div>
          <button type="button" className="icon-btn" onClick={() => uiActions.closeProfileModal()} aria-label="关闭">
            <IconX size={19} />
          </button>
        </header>

        <div className="form-modal-body">
          <div className="field-block">
            <div className="m-field-label">
              从预设快速填充
              <span className="field-label-note">会覆盖名称、命令与参数，不影响环境变量与代理</span>
            </div>
            <div className="preset-row">
              {MODEL_PRESETS.map((preset) => {
                const a = ACCENTS[preset.accent];
                return (
                  <button
                    key={preset.key}
                    type="button"
                    className={cn('preset-chip', presetKey === preset.key && 'active')}
                    onClick={() => applyPreset(preset)}
                    data-testid={`preset-${preset.key}`}
                  >
                    <span className="preset-dot" style={{ background: a.bg, color: a.fg }}>
                      {preset.label.slice(0, 1)}
                    </span>
                    {preset.label}
                  </button>
                );
              })}
            </div>
          </div>

          <div className="field-grid two">
            <div>
              <label className="m-field-label" htmlFor="profile-name">
                模型名称 <span className="field-req">*</span>
              </label>
              <input
                id="profile-name"
                className={cn('m-input', errors.name && 'has-error')}
                value={form.name}
                onChange={(e) => {
                  patch({ name: e.target.value });
                  setPresetKey(null);
                }}
                placeholder="例如：Claude Code"
                autoFocus
                data-testid="profile-name-input"
              />
              {errors.name ? <div className="field-error">{errors.name}</div> : null}
            </div>
            <div>
              <div className="m-field-label">标识色</div>
              <div className="accent-row inline" role="radiogroup" aria-label="模型标识色">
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
            <label className="m-field-label" htmlFor="profile-desc">
              简介
            </label>
            <input
              id="profile-desc"
              className="m-input"
              value={form.description}
              onChange={(e) => patch({ description: e.target.value })}
              placeholder="这个代理适合做什么？会在选择器里作为说明展示。"
            />
          </div>

          <div className="acp-config-box">
            <div className="acp-config-head">
              <span className="acp-config-badge">ACP</span>
              <div>
                <strong>启动配置</strong>
                <span>Nookmoor 会在需要时启动该进程，通过 stdin / stdout 交换 ACP JSON-RPC 消息</span>
              </div>
            </div>

            <div className="field-grid two">
              <div>
                <label className="m-field-label" htmlFor="profile-command">
                  启动命令 <span className="field-req">*</span>
                </label>
                <input
                  id="profile-command"
                  className={cn('m-input mono-input', errors.command && 'has-error')}
                  value={form.command}
                  onChange={(e) => {
                    patch({ command: e.target.value });
                    setPresetKey(null);
                  }}
                  placeholder="opencode / npx / node / /usr/local/bin/agent"
                  spellCheck={false}
                  data-testid="profile-command-input"
                />
                {errors.command ? <div className="field-error">{errors.command}</div> : null}
              </div>
              <div>
                <label className="m-field-label" htmlFor="profile-args">
                  启动参数
                  <span className="field-label-note">每行一个参数</span>
                </label>
                <textarea
                  id="profile-args"
                  className="m-input mono-input"
                  value={form.argsText}
                  onChange={(e) => {
                    patch({ argsText: e.target.value });
                    setPresetKey(null);
                  }}
                  placeholder={'acp\n--port 0'}
                  rows={3}
                  spellCheck={false}
                />
              </div>
            </div>

            <div style={{ marginTop: 14 }}>
              <div className="m-field-label">
                网络代理
                <span className="field-label-note">仅对此模型进程生效</span>
              </div>
              <input
                className="m-input mono-input"
                value={form.proxy}
                onChange={(e) => patch({ proxy: e.target.value })}
                placeholder="http://127.0.0.1:7890 或 socks5://127.0.0.1:1080"
                spellCheck={false}
                data-testid="profile-proxy-input"
              />
              <div className="m-field-hint">
                可选。填写后会自动注入 <span className="code-inline">HTTP_PROXY</span>{' '}
                <span className="code-inline">HTTPS_PROXY</span>{' '}
                <span className="code-inline">ALL_PROXY</span>（含小写变量）到该代理的运行环境。
              </div>
            </div>

            <div style={{ marginTop: 14 }}>
              <div className="m-field-label">
                环境变量
                <button
                  type="button"
                  className="link-btn"
                  onClick={() => patch({ env: [...form.env, { key: '', value: '' }] })}
                >
                  <IconPlus size={13} /> 添加变量
                </button>
              </div>
              {form.env.length === 0 ? (
                <div className="env-empty">还没有环境变量。可以添加 API Key、Base URL 或代理认证等配置。</div>
              ) : (
                <div className="env-list">
                  {form.env.map((row, index) => (
                    <div className="env-row" key={index}>
                      <input
                        className="m-input mono-input"
                        value={row.key}
                        placeholder="变量名，例如 ANTHROPIC_API_KEY"
                        spellCheck={false}
                        onChange={(e) => {
                          const next = form.env.map((r, i) => (i === index ? { ...r, key: e.target.value } : r));
                          patch({ env: next });
                        }}
                      />
                      <input
                        className="m-input mono-input"
                        value={row.value}
                        placeholder="变量值"
                        spellCheck={false}
                        onChange={(e) => {
                          const next = form.env.map((r, i) => (i === index ? { ...r, value: e.target.value } : r));
                          patch({ env: next });
                        }}
                      />
                      <button
                        type="button"
                        className="icon-btn sm env-remove"
                        aria-label="移除此环境变量"
                        onClick={() => patch({ env: form.env.filter((_, i) => i !== index) })}
                      >
                        <IconTrash size={15} />
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </div>
          </div>

          <div className="profile-switch-row">
            <label className="profile-switch-item">
              <Switch
                checked={form.enabled}
                onChange={(e) => patch({ enabled: e.currentTarget.checked })}
                size="sm"
                color="moss"
              />
              <span>
                <strong>启用此模型</strong>
                <small>停用后不会出现在对话或 Bot 的模型选择器中</small>
              </span>
            </label>
            <label className="profile-switch-item">
              <Switch
                checked={isDefault}
                onChange={(e) => setIsDefault(e.currentTarget.checked)}
                size="sm"
                color="moss"
              />
              <span>
                <strong>设为默认模型</strong>
                <small>新建对话与 Bot 时默认使用</small>
              </span>
            </label>
          </div>

          <div className="field-block">
            <label className="m-field-label" htmlFor="profile-concurrency">
              并发上限
              <span className="field-label-note">同一 Agent 同时运行的最大轮次数，超出后自动排队</span>
            </label>
            <input
              id="profile-concurrency"
              type="number"
              min={1}
              max={64}
              step={1}
              className="m-input"
              style={{ maxWidth: 160 }}
              value={form.maxConcurrent}
              onChange={(e) => patch({ maxConcurrent: e.target.value })}
              onBlur={() => patch({ maxConcurrent: String(profileMaxConcurrent({ maxConcurrent: Number(form.maxConcurrent) })) })}
              data-testid="profile-concurrency-input"
            />
          </div>

          {testResult ? (
            <div className={cn('test-result', testResult.ok ? 'ok' : 'error')} data-testid="profile-test-result">
              <span className="test-result-icon">
                {testResult.ok ? <IconCircleCheck size={18} /> : <IconAlertTriangle size={18} />}
              </span>
              <div className="test-result-copy">
                {testResult.ok ? (
                  <>
                    <strong>
                      连接成功 · {testResult.agentInfo?.title || testResult.agentInfo?.name || form.name}
                      {testResult.agentInfo?.version ? ` ${testResult.agentInfo.version}` : ''}
                    </strong>
                    <span>
                      协议 v{testResult.protocolVersion ?? 1} · 握手耗时 {formatDuration(testResult.durationMs) || '—'}
                      {testCaps?.loadSession ? ' · 支持恢复会话' : ''}
                      {testCaps?.promptCapabilities?.image ? ' · 支持图片输入' : ''}
                    </span>
                  </>
                ) : (
                  <>
                    <strong>连接失败</strong>
                    <span>{testResult.error || '无法完成 ACP initialize 握手'}</span>
                    {testResult.stderrTail ? <pre>{testResult.stderrTail}</pre> : null}
                  </>
                )}
              </div>
            </div>
          ) : null}
        </div>

        <footer className="form-modal-foot">
          <button
            type="button"
            className="btn btn-soft"
            onClick={() => void runTest()}
            disabled={testing || saving}
            data-testid="profile-test"
          >
            {testing ? <IconLoader2 size={15} className="spin" /> : <IconShieldCheck size={15} />}
            {testing ? '正在握手…' : '测试连接'}
          </button>
          <div className="form-modal-foot-actions">
            <button type="button" className="btn btn-soft" onClick={() => uiActions.closeProfileModal()} disabled={saving}>
              取消
            </button>
            <button type="button" className="btn btn-ink" onClick={() => void save()} disabled={saving} data-testid="profile-save">
              {saving ? <IconLoader2 size={15} className="spin" /> : null}
              {editing ? '保存修改' : '添加模型'}
            </button>
          </div>
        </footer>
      </div>
    </Modal>
  );
}
