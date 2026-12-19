import { t, useI18n, errorMessage } from '../../lib/i18n';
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
import { useImeEnter } from '../../lib/useImeEnter';
import { useAppData, useSetAppData } from '../../lib/appData';
import { cn, newId, nowIso, projectNameFromPath, shortenPath } from '../../lib/format';
import { uiActions, uiStore } from '../../lib/uiStore';
import { BotAvatar } from '../BotAvatar';

const defaultProtocol = () => [
  t('bot.protocolIntro'),
  '',
  t('bot.protocolHeading'),
  t('bot.protocolRead'),
  t('bot.protocolGround'),
  t('bot.protocolWork'),
  t('bot.protocolDeliver'),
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
  const bindTextarea = useImeEnter();
  const { t } = useI18n();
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
    protocol: defaultProtocol(),
    modelId: '',
  });
  const [info, setInfo] = useState<ProjectInfo | null>(null);
  const [inspecting, setInspecting] = useState(false);
  const [inspectError, setInspectError] = useState<{ text: () => string } | null>(null);
  const [touchedInspect, setTouchedInspect] = useState(false);
  const [errors, setErrors] = useState<Partial<Record<keyof FormState, () => string>>>({});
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
        setInspectError({ text: () => t('bot.pathInvalid') });
      }
    } catch (error) {
      setInfo(null);
      setInspectError({ text: () => errorMessage(error) });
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
        protocol: defaultProtocol(),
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
      notifications.show({ title: t('bot.pickerFailed'), message: errorMessage(error), color: 'red' });
    }
  };

  const submit = async () => {
    const nextErrors: Partial<Record<keyof FormState, () => string>> = {};
    if (!form.name.trim()) nextErrors.name = () => t('bot.nameRequired');
    if (!form.projectPath.trim()) nextErrors.projectPath = () => t('bot.pathRequired');
    else if (touchedInspect && info && (!info.exists || !info.isDir)) {
      nextErrors.projectPath = () => t('bot.noDirectory');
    }
    if (!form.modelId) nextErrors.modelId = () => t('bot.modelRequired');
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
          setErrors((prev) => ({ ...prev, projectPath: () => errorMessage(error) }));
          return;
        }
        if (!finalInfo.exists || !finalInfo.isDir) {
          setErrors((prev) => ({ ...prev, projectPath: () => t('bot.pathInvalid') }));
          return;
        }
      }

      const existing = botModal.bot;
      const now = nowIso();
      const bot: Bot = {
        id: existing?.id ?? newId('bot'),
        name: form.name.trim(),
        role: form.role.trim() || t('bot.roleDefault'),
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
        title: editing ? t('bot.updated') : t('bot.ready', { name: bot.name }),
        message: editing ? t('bot.nextSession') : t('bot.projectLinked', { project: projectNameFromPath(bot.projectPath) }),
        color: 'green',
      });
      if (!editing) {
        void navigate({ to: '/bots/$botId', params: { botId: bot.id }, search: { tab: 'chat' } });
      }
    } catch (error) {
      notifications.show({
        title: t('bot.saveFailed'),
        message: errorMessage(error),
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
              <h2>{editing ? t('common.editNamed', { name: botModal.bot?.name ?? '' }) : t('bot.new')}</h2>
              <p>{editing ? t('bot.editSubtitle') : t('bot.createSubtitle')}</p>
            </div>
          </div>
          <button type="button" className="icon-btn" onClick={() => uiActions.closeBotModal()} aria-label={t('common.close')}>
            <IconX size={19} />
          </button>
        </header>

        <div className="form-modal-body">
          <div className="field-grid two">
            <div>
              <label className="m-field-label" htmlFor="bot-name">
                {t('bot.name')} <span className="field-req">*</span>
              </label>
              <input
                id="bot-name"
                className={cn('m-input', errors.name && 'has-error')}
                value={form.name}
                onChange={(e) => patch({ name: e.target.value })}
                placeholder={t('bot.nameExample')}
                autoFocus
                data-testid="bot-name-input"
              />
              {errors.name ? <div className="field-error">{errors.name()}</div> : null}
            </div>
            <div>
              <label className="m-field-label" htmlFor="bot-role">
                {t('bot.role')}
              </label>
              <input
                id="bot-role"
                className="m-input"
                value={form.role}
                onChange={(e) => patch({ role: e.target.value })}
                placeholder={t('bot.roleExample')}
                data-testid="bot-role-input"
              />
            </div>
          </div>

          <div className="field-block">
            <div className="m-field-label">
              {t('bot.avatarColor')}
              <span className="field-preview">
                <BotAvatar avatar={form.avatar} accentKey={form.accent} size={26} radius={8} />
              </span>
            </div>
            <div className="identity-picker">
              <div className="emoji-grid" role="radiogroup" aria-label={t('bot.avatar')}>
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
              <div className="accent-row" role="radiogroup" aria-label={t('bot.color')}>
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
              {t('bot.memory')} <span className="field-req">*</span>
              <span className="field-label-note">{t('bot.memoryHint')}</span>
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
                  placeholder={t('bot.pathExample')}
                  data-testid="bot-project-input"
                />
              </div>
              <button type="button" className="btn btn-soft" onClick={() => void chooseFolder()}>
                <IconFolderOpen size={16} /> {t('bot.chooseFolder')}
              </button>
              <button
                type="button"
                className="btn btn-soft btn-icon"
                onClick={() => void inspect(form.projectPath)}
                disabled={!form.projectPath.trim() || inspecting}
                aria-label={t('bot.recheck')}
                title={t('bot.recheck')}
              >
                {inspecting ? <IconLoader2 size={16} className="spin" /> : <IconRefresh size={16} />}
              </button>
            </div>
            {errors.projectPath ? <div className="field-error">{errors.projectPath()}</div> : null}

            {inspectError ? <div className="project-inspect error">{inspectError.text()}</div> : null}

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
                      <span className="pill pill-neutral">{t('bot.noInstructions')}</span>
                    )}
                    {info.topEntries.length > 0 ? (
                      <span className="pill pill-neutral">{t('bot.entries', { count: info.topEntries.length })}</span>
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
                      {showAgentsMd ? t('bot.hideSummary') : t('bot.showSummary')}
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
                {t('bot.localOnly')}
              </div>
            ) : null}
          </div>

          <div className="field-block">
            <label className="m-field-label" htmlFor="bot-protocol">
              {t('bot.instructions')}
              <button type="button" className="link-btn" onClick={() => patch({ protocol: defaultProtocol() })}>
                {t('bot.restoreTemplate')}
              </button>
            </label>
            <textarea
              ref={bindTextarea}
              id="bot-protocol"
              className="m-input protocol-textarea"
              value={form.protocol}
              onChange={(e) => patch({ protocol: e.target.value })}
              rows={6}
              placeholder={t('bot.instructionsHint')}
              data-testid="bot-protocol-input"
            />
            <div className="m-field-hint">
              {t('bot.instructionsInfo')}
            </div>
          </div>

          <div className="field-block">
            <label className="m-field-label">
              {t('settings.defaultModel')}
              <span className="field-label-note">{t('bot.modelInfo')}</span>
            </label>
            <Select
              className="nookmoor-select"
              data={(data?.profiles ?? []).map((p) => ({
                value: p.id,
                label: p.enabled ? p.name : t('model.disabledName', { name: p.name }),
              }))}
              value={form.modelId || null}
              onChange={(value) => patch({ modelId: value ?? '' })}
              placeholder={t('bot.pickDefault')}
              checkIconPosition="right"
              allowDeselect={false}
              error={errors.modelId?.()}
              data-testid="bot-model-select"
            />
          </div>
        </div>

        <footer className="form-modal-foot">
          <span className="form-modal-foot-note">
            {editing ? t('bot.historyHint') : t('bot.editLater')}
          </span>
          <div className="form-modal-foot-actions">
            <button type="button" className="btn btn-soft" onClick={() => uiActions.closeBotModal()} disabled={saving}>
              {t('common.cancel')}
            </button>
            <button type="button" className="btn btn-ink" onClick={() => void submit()} disabled={saving} data-testid="bot-save">
              {saving ? <IconLoader2 size={16} className="spin" /> : null}
              {editing ? t('common.saveChanges') : t('bot.create')}
            </button>
          </div>
        </footer>
      </div>
    </Modal>
  );
}
