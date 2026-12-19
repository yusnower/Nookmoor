import { t, useI18n, Trans, errorMessage } from '../../lib/i18n';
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
import { useImeEnter } from '../../lib/useImeEnter';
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
    get description() { return t('preset.opencode'); },
    command: 'opencode',
    args: ['acp'],
    accent: 'sky',
  },
  {
    key: 'codex',
    label: 'Codex',
    name: 'Codex',
    get description() { return t('preset.codex'); },
    command: 'codex-acp',
    args: [],
    accent: 'lime',
  },
  {
    key: 'claude',
    label: 'Claude Code',
    name: 'Claude Code',
    get description() { return t('preset.claude'); },
    command: 'npx',
    args: ['-y', '@agentclientprotocol/claude-agent-acp'],
    accent: 'coral',
  },
  {
    key: 'gemini',
    label: 'Gemini CLI',
    name: 'Gemini CLI',
    get description() { return t('preset.gemini'); },
    command: 'gemini',
    args: ['--acp'],
    accent: 'violet',
  },
  {
    key: 'kimi',
    label: 'Kimi',
    name: 'Kimi Code',
    get description() { return t('preset.kimi'); },
    command: 'kimi',
    args: ['acp'],
    accent: 'teal',
  },
  {
    key: 'minimax',
    label: 'MiniMax',
    name: 'MiniMax Code',
    get description() { return t('preset.minimax'); },
    command: 'mcode',
    args: ['acp'],
    accent: 'rose',
  },
  {
    key: 'antigravity',
    get label() { return t('preset.antigravityName'); },
    get name() { return t('preset.antigravityName'); },
    get description() { return t('preset.antigravity'); },
    command: 'agy',
    args: ['acp'],
    accent: 'ink',
  },
  {
    key: 'qwen',
    label: 'Qwen Code',
    name: 'Qwen Code',
    get description() { return t('preset.qwen'); },
    command: 'qwen',
    args: ['--acp'],
    accent: 'amber',
  },
  {
    key: 'goose',
    label: 'Goose',
    name: 'Goose',
    get description() { return t('preset.goose'); },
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
  const bindTextarea = useImeEnter();
  const { t } = useI18n();
  const modal = useSelector(uiStore, (s) => s.profileModal);
  const { data } = useAppData();
  const setAppData = useSetAppData();
  const editing = !!modal.profile;

  const [form, setForm] = useState<ProfileForm>(EMPTY_FORM);
  const [isDefault, setIsDefault] = useState(false);
  const [presetKey, setPresetKey] = useState<string | null>(null);
  const [errors, setErrors] = useState<{ name?: () => string; command?: () => string }>({});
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
    const next: { name?: () => string; command?: () => string } = {};
    if (!form.name.trim()) next.name = () => t('model.nameRequired');
    if (!form.command.trim()) next.command = () => t('model.commandRequired');
    setErrors(next);
    return Object.keys(next).length === 0;
  };

  const runTest = async () => {
    if (testing) return;
    if (!form.command.trim()) {
      setErrors((e) => ({ ...e, command: () => t('model.testRequired') }));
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
        error: errorMessage(error),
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
        title: editing ? t('model.updated') : t('model.added', { name: profile.name }),
        message: editing ? t('model.nextSession') : t('model.pickHint'),
        color: 'green',
      });
    } catch (error) {
      notifications.show({
        title: t('model.saveFailed'),
        message: errorMessage(error),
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
              <h2>{editing ? t('common.editNamed', { name: modal.profile?.name ?? '' }) : t('model.add')}</h2>
              <p>{t('model.description')}</p>
            </div>
          </div>
          <button type="button" className="icon-btn" onClick={() => uiActions.closeProfileModal()} aria-label={t('common.close')}>
            <IconX size={19} />
          </button>
        </header>

        <div className="form-modal-body">
          <div className="field-block">
            <div className="m-field-label">
              {t('model.quickFill')}
              <span className="field-label-note">{t('model.presetNote')}</span>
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
                {t('model.name')} <span className="field-req">*</span>
              </label>
              <input
                id="profile-name"
                className={cn('m-input', errors.name && 'has-error')}
                value={form.name}
                onChange={(e) => {
                  patch({ name: e.target.value });
                  setPresetKey(null);
                }}
                placeholder={t('model.nameExample')}
                autoFocus
                data-testid="profile-name-input"
              />
              {errors.name ? <div className="field-error">{errors.name()}</div> : null}
            </div>
            <div>
              <div className="m-field-label">{t('model.color')}</div>
              <div className="accent-row inline" role="radiogroup" aria-label={t('model.modelColor')}>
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
              {t('model.summary')}
            </label>
            <input
              id="profile-desc"
              className="m-input"
              value={form.description}
              onChange={(e) => patch({ description: e.target.value })}
              placeholder={t('model.summaryHint')}
            />
          </div>

          <div className="acp-config-box">
            <div className="acp-config-head">
              <span className="acp-config-badge">ACP</span>
              <div>
                <strong>{t('model.launch')}</strong>
                <span>{t('model.launchInfo')}</span>
              </div>
            </div>

            <div className="field-grid two">
              <div>
                <label className="m-field-label" htmlFor="profile-command">
                  {t('model.command')} <span className="field-req">*</span>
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
                {errors.command ? <div className="field-error">{errors.command()}</div> : null}
              </div>
              <div>
                <label className="m-field-label" htmlFor="profile-args">
                  {t('model.args')}
                  <span className="field-label-note">{t('model.onePerLine')}</span>
                </label>
                <textarea
                  ref={bindTextarea}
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
                {t('model.proxy')}
                <span className="field-label-note">{t('model.proxyOnly')}</span>
              </div>
              <input
                className="m-input mono-input"
                value={form.proxy}
                onChange={(e) => patch({ proxy: e.target.value })}
                placeholder={t('model.proxyExample')}
                spellCheck={false}
                data-testid="profile-proxy-input"
              />
              <div className="m-field-hint">
                <Trans id="model.proxyHint" values={{
                  variables: <span className="code-inline">HTTP_PROXY HTTPS_PROXY ALL_PROXY</span>,
                }} />
              </div>
            </div>

            <div style={{ marginTop: 14 }}>
              <div className="m-field-label">
                {t('model.env')}
                <button
                  type="button"
                  className="link-btn"
                  onClick={() => patch({ env: [...form.env, { key: '', value: '' }] })}
                >
                  <IconPlus size={13} /> {t('model.addEnv')}
                </button>
              </div>
              {form.env.length === 0 ? (
                <div className="env-empty">{t('model.noEnv')}</div>
              ) : (
                <div className="env-list">
                  {form.env.map((row, index) => (
                    <div className="env-row" key={index}>
                      <input
                        className="m-input mono-input"
                        value={row.key}
                        placeholder={t('model.envName')}
                        spellCheck={false}
                        onChange={(e) => {
                          const next = form.env.map((r, i) => (i === index ? { ...r, key: e.target.value } : r));
                          patch({ env: next });
                        }}
                      />
                      <input
                        className="m-input mono-input"
                        value={row.value}
                        placeholder={t('model.envValue')}
                        spellCheck={false}
                        onChange={(e) => {
                          const next = form.env.map((r, i) => (i === index ? { ...r, value: e.target.value } : r));
                          patch({ env: next });
                        }}
                      />
                      <button
                        type="button"
                        className="icon-btn sm env-remove"
                        aria-label={t('model.removeEnv')}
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
                <strong>{t('model.enable')}</strong>
                <small>{t('model.enableInfo')}</small>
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
                <strong>{t('model.setDefault')}</strong>
                <small>{t('model.defaultInfo')}</small>
              </span>
            </label>
          </div>

          <div className="field-block">
            <label className="m-field-label" htmlFor="profile-concurrency">
              {t('model.limit')}
              <span className="field-label-note">{t('model.limitInfo')}</span>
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
                      {t('model.connected')} {testResult.agentInfo?.title || testResult.agentInfo?.name || form.name}
                      {testResult.agentInfo?.version ? ` ${testResult.agentInfo.version}` : ''}
                    </strong>
                    <span>
                      {t('model.protocol')}{testResult.protocolVersion ?? 1} {t('model.handshake')} {formatDuration(testResult.durationMs) || '—'}
                      {testCaps?.loadSession ? t('model.resumable') : ''}
                      {testCaps?.promptCapabilities?.image ? t('model.images') : ''}
                    </span>
                  </>
                ) : (
                  <>
                    <strong>{t('model.connectionFailed')}</strong>
                    <span>{testResult.error ? errorMessage(testResult.error) : t('model.handshakeFailed')}</span>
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
            {testing ? t('model.connecting') : t('model.test')}
          </button>
          <div className="form-modal-foot-actions">
            <button type="button" className="btn btn-soft" onClick={() => uiActions.closeProfileModal()} disabled={saving}>
              {t('common.cancel')}
            </button>
            <button type="button" className="btn btn-ink" onClick={() => void save()} disabled={saving} data-testid="profile-save">
              {saving ? <IconLoader2 size={15} className="spin" /> : null}
              {editing ? t('common.saveChanges') : t('model.add')}
            </button>
          </div>
        </footer>
      </div>
    </Modal>
  );
}
