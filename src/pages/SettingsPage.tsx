import { resetInputs } from '../lib/useComposerInput';
import { formatPercent, LOCALES, LOCALE_LABELS, isLocale, t, useI18n, Trans, profileDescription, errorMessage } from '../lib/i18n';
import { useAppearance } from '../lib/appearance';
import { useState, type ReactNode } from 'react';
import { useNavigate, useRouterState } from '@tanstack/react-router';
import { Menu, Select, Switch, Tooltip } from '@mantine/core';
import { notifications } from '@mantine/notifications';
import {
  IconAdjustmentsHorizontal,
  IconDeviceDesktop,
  IconSun,
  IconMoon,
  IconPalette,
  IconAlertTriangle,
  IconBell,
  IconBolt,
  IconChartBar,
  IconCheck,
  IconChevronDown,
  IconChevronUp,
  IconCircleCheck,
  IconCopy,
  IconCpu,
  IconDots,
  IconFolder,
  IconInfoCircle,
  IconKeyboard,
  IconLoader2,
  IconPencil,
  IconPlus,
  IconRefresh,
  IconServer,
  IconShieldCheck,
  IconSparkles,
  IconTerminal2,
  IconTrash,
} from '@tabler/icons-react';
import type { AgentProfile, AgentTestResult, AppData, QuotaMeter, QuotaPool, Settings } from '../types';
import { accent } from '../lib/accents';
import { bridge } from '../lib/bridge';
import { profileMaxConcurrent, useAppData, useSetAppData } from '../lib/appData';
import { clearAllDrafts } from '../lib/streamStore';
import { uiActions } from '../lib/uiStore';
import { cn, formatDuration, formatRelativeTime, isMacPlatform, shortenPath, truncate } from '../lib/format';
import {
  collectProfileUsage,
  flattenQuotaMeters,
  formatQuotaAmount,
  formatResetAt,
  formatUsageTotals,
  meterPercent,
  quotaMeterLabel,
  quotaWindowLabel,
} from '../lib/usage';
import { BrandMark } from '../components/BrandMark';
import { MODEL_PRESETS } from '../components/settings/ModelFormModal';

type SettingsTab = 'models' | 'appearance' | 'general' | 'about';

const TABS: Array<{ key: SettingsTab; label: string; icon: ReactNode }> = [
  { key: 'models', get label() { return t('settings.models'); }, icon: <IconCpu size={16} /> },
  { key: 'appearance', get label() { return t('settings.appearance'); }, icon: <IconPalette size={16} /> },
  { key: 'general', get label() { return t('settings.general'); }, icon: <IconAdjustmentsHorizontal size={16} /> },
  { key: 'about', get label() { return t('settings.about'); }, icon: <IconInfoCircle size={16} /> },
];

function parseTab(searchStr: string): SettingsTab {
  const value = new URLSearchParams(searchStr).get('tab');
  return value === 'appearance' || value === 'general' || value === 'about' ? value : 'models';
}

/* -------------------------------- models tab ------------------------------- */

function commandOf(profile: AgentProfile): string {
  const args = profile.args.length ? ` ${profile.args.join(' ')}` : '';
  return `${profile.command}${args}`;
}

function proxyHost(proxy?: string): string {
  if (!proxy) return '';
  try {
    const url = new URL(proxy);
    return url.host;
  } catch {
    return truncate(proxy, 26);
  }
}

function quotaStatusTone(meter: QuotaMeter, pool: QuotaPool): 'ok' | 'warning' | 'exceeded' {
  if (meter.status === 'exceeded' || pool.state === 'exhausted') return 'exceeded';
  if (meter.status === 'warning') return 'warning';
  return 'ok';
}

function poolStateLabel(state?: string | null): string {
  if (state === 'available') return t('quota.available');
  if (state === 'exhausted') return t('quota.exhausted');
  if (state === 'unavailable') return t('quota.unavailable');
  return state ?? t('common.unknown');
}

function QuotaMeterRow({ meter, pool }: { meter: QuotaMeter; pool: QuotaPool }) {
  const { t } = useI18n();
  const percent = meterPercent(meter);
  const tone = quotaStatusTone(meter, pool);
  const reset = formatResetAt(meter.resetsAt);
  const amount = formatQuotaAmount(meter);
  return (
    <div className="quota-meter" data-testid="quota-meter">
      <div className="quota-meter-head">
        <span className="quota-meter-label">{quotaMeterLabel(meter)}</span>
        <span className={cn('quota-meter-value', tone)}>
          {percent != null ? formatPercent(percent, 1) : amount || '—'}
        </span>
      </div>
      {percent != null ? (
        <div className="quota-meter-bar" aria-hidden="true">
          <span
            className={cn('quota-meter-fill', tone)}
            style={{ width: `${Math.min(100, Math.max(0, percent))}%` }}
          />
        </div>
      ) : null}
      {amount || reset || tone === 'exceeded' ? (
        <div className="quota-meter-foot">
          {percent != null && amount ? <span>{amount}</span> : null}
          {reset ? <span title={meter.resetsAt ?? undefined}>{reset}</span> : null}
          {tone === 'exceeded' ? <span className="quota-meter-exceeded">{t('quota.reached')}</span> : null}
        </div>
      ) : null}
    </div>
  );
}

function ModelsTab({ data }: { data: AppData }) {
  const { t } = useI18n();
  const setAppData = useSetAppData();
  const [tests, setTests] = useState<Record<string, { loading?: boolean; result?: AgentTestResult }>>({});
  const [togglingId, setTogglingId] = useState<string | null>(null);
  const [usageOpen, setUsageOpen] = useState<Record<string, boolean>>({});
  const [usageLoading, setUsageLoading] = useState<Record<string, boolean>>({});
  const [usageErrors, setUsageErrors] = useState<Record<string, string | null>>({});
  const [concurrencyDrafts, setConcurrencyDrafts] = useState<Record<string, string>>({});
  const profileQuotas = data.profileQuotas ?? {};

  const clampConcurrency = (raw: number): number => Math.min(64, Math.max(1, Math.round(raw)));

  const changeConcurrency = (profile: AgentProfile, raw: number) => {
    const current = profileMaxConcurrent(profile);
    const next = clampConcurrency(raw);
    if (next === current) return;
    // Optimistically update the inline stepper, then persist through saveProfile.
    setAppData({
      ...data,
      profiles: data.profiles.map((p) => (p.id === profile.id ? { ...p, maxConcurrent: next } : p)),
    });
    void bridge
      .saveProfile({ ...profile, maxConcurrent: next })
      .then((nextData) => setAppData(nextData))
      .catch((error) => {
        setAppData({
          ...data,
          profiles: data.profiles.map((p) => (p.id === profile.id ? { ...p, maxConcurrent: current } : p)),
        });
        notifications.show({
          title: t('settings.updateLimitFailed'),
          message: errorMessage(error),
          color: 'red',
        });
      });
  };

  const displayedConcurrency = (profile: AgentProfile): string =>
    concurrencyDrafts[profile.id] ?? String(profileMaxConcurrent(profile));

  const clearConcurrencyDraft = (profileId: string) => {
    setConcurrencyDrafts((prev) => {
      const copy = { ...prev };
      delete copy[profileId];
      return copy;
    });
  };

  const commitConcurrencyDraft = (profile: AgentProfile) => {
    const raw = concurrencyDrafts[profile.id];
    if (raw === undefined) return;
    clearConcurrencyDraft(profile.id);
    const parsed = Number(raw);
    if (!Number.isFinite(parsed)) return;
    changeConcurrency(profile, clampConcurrency(parsed));
  };

  const stepConcurrency = (profile: AgentProfile, delta: number) => {
    const draft = concurrencyDrafts[profile.id];
    const parsedDraft = draft !== undefined ? Number(draft) : NaN;
    const base =
      Number.isFinite(parsedDraft) && parsedDraft > 0 ? clampConcurrency(parsedDraft) : profileMaxConcurrent(profile);
    clearConcurrencyDraft(profile.id);
    changeConcurrency(profile, clampConcurrency(base + delta));
  };

  const refreshQuota = async (profile: AgentProfile) => {
    setUsageLoading((prev) => ({ ...prev, [profile.id]: true }));
    setUsageErrors((prev) => ({ ...prev, [profile.id]: null }));
    try {
      const next = await bridge.refreshProfileQuota(profile.id);
      setAppData(next);
    } catch (error) {
      setUsageErrors((prev) => ({
        ...prev,
        [profile.id]: errorMessage(error),
      }));
    } finally {
      setUsageLoading((prev) => {
        const copy = { ...prev };
        delete copy[profile.id];
        return copy;
      });
    }
  };

  const toggleUsage = (profile: AgentProfile) => {
    const nextOpen = !usageOpen[profile.id];
    setUsageOpen((prev) => ({ ...prev, [profile.id]: nextOpen }));
    if (nextOpen) void refreshQuota(profile);
  };

  const runTest = async (profile: AgentProfile) => {
    setTests((prev) => ({ ...prev, [profile.id]: { loading: true } }));
    try {
      const result = await bridge.testProfile(profile);
      setTests((prev) => ({ ...prev, [profile.id]: { result } }));
    } catch (error) {
      setTests((prev) => ({
        ...prev,
        [profile.id]: {
          result: { ok: false, durationMs: 0, error: errorMessage(error) },
        },
      }));
    }
  };

  const toggleEnabled = async (profile: AgentProfile, enabled: boolean) => {
    setTogglingId(profile.id);
    try {
      let next = await bridge.saveProfile({ ...profile, enabled });
      if (!enabled && next.settings.defaultModelId === profile.id) {
        const fallback = next.profiles.find((p) => p.enabled && p.id !== profile.id);
        if (fallback) next = await bridge.saveSettings({ ...next.settings, defaultModelId: fallback.id });
      }
      setAppData(next);
    } catch (error) {
      notifications.show({ title: t('settings.updateFailed'), message: errorMessage(error), color: 'red' });
    } finally {
      setTogglingId(null);
    }
  };

  const removeProfile = (profile: AgentProfile) => {
    uiActions.confirm({
      title: () => t('settings.deleteQuestion', { name: profile.name }),
      message: () => t('settings.deleteWarning'),
      confirmLabel: () => t('settings.delete'),
      tone: 'danger',
      onConfirm: async () => {
        try {
          const next = await bridge.deleteProfile(profile.id);
          setAppData(next);
          notifications.show({ title: t('settings.deleted'), message: profile.name, color: 'green' });
        } catch (error) {
          notifications.show({ title: t('settings.deleteFailed'), message: errorMessage(error), color: 'red' });
        }
      },
    });
  };

  const copyCommand = async (profile: AgentProfile) => {
    try {
      await navigator.clipboard.writeText(commandOf(profile));
      notifications.show({ title: t('settings.commandCopied'), message: commandOf(profile), color: 'green' });
    } catch {
      notifications.show({ title: t('common.copyFailed'), message: t('common.noClipboard'), color: 'red' });
    }
  };

  return (
    <div className="settings-tab-body fade-up">
      <section className="acp-intro">
        <div className="acp-intro-copy">
          <div className="acp-intro-eyebrow">
            <span className="acp-intro-dot" /> AGENT CLIENT PROTOCOL
          </div>
          <h2>{t('settings.capabilities')}</h2>
          <p>
            {t('settings.capabilitiesInfo')}
          </p>
          <div className="acp-intro-pills">
            <span>stdio JSON-RPC</span>
            <span>session/prompt</span>
            <span>session/request_permission</span>
            <span>fs/read_text_file</span>
          </div>
        </div>
        <div className="acp-flow" aria-hidden="true">
          <div className="acp-flow-node client">
            <BrandMark size={24} />
            <div>
              <strong>Nookmoor</strong>
              <span>{t('settings.acpClient')}</span>
            </div>
          </div>
          <div className="acp-flow-link">
            <span />
            <em>JSON-RPC</em>
            <span />
          </div>
          <div className="acp-flow-agents">
            {MODEL_PRESETS.slice(0, 8).map((p) => (
              <span key={p.key} className="acp-flow-agent">
                <i style={{ background: accent(p.accent).bg, color: accent(p.accent).fg }}>{p.label.slice(0, 1)}</i>
                {p.label}
              </span>
            ))}
            <span className="acp-flow-agent more">{t('settings.anyAgent')}</span>
          </div>
        </div>
      </section>

      <div className="settings-section-head">
        <div>
          <h3>{t('settings.configured')}</h3>
          <p>{t('settings.modelCount', { count: data.profiles.length })}</p>
        </div>
        <button type="button" className="btn btn-ink" onClick={() => uiActions.openProfileModal()} data-testid="add-model">
          <IconPlus size={16} /> {t('model.add')}
        </button>
      </div>

      <div className="model-list">
        {data.profiles.map((profile) => {
          const a = accent(profile.accent);
          const isDefault = data.settings.defaultModelId === profile.id;
          const test = tests[profile.id];
          const caps = test?.result?.capabilities as
            | { loadSession?: boolean; promptCapabilities?: { image?: boolean } }
            | undefined;
          const quota = profileQuotas[profile.id];
          const visibleMeters = quota
            ? flattenQuotaMeters(quota.pools)
                .filter(({ meter }) => meterPercent(meter) !== null)
                .slice(0, 2)
            : [];
          const panelOpen = !!usageOpen[profile.id];
          const usageBusy = !!usageLoading[profile.id];
          const usageError = usageErrors[profile.id];
          const localUsage = panelOpen ? collectProfileUsage(data, profile.id) : null;
          return (
            <article
              key={profile.id}
              className={cn('model-card', !profile.enabled && 'is-disabled')}
              data-testid="model-card"
              data-profile-id={profile.id}
            >
              <div className="model-card-main">
                <span className="model-card-icon" style={{ background: a.bg, color: a.fg }}>
                  <IconSparkles size={19} />
                </span>
                <div className="model-card-copy">
                  <div className="model-card-title">
                    <strong>{profile.name}</strong>
                    {isDefault ? <span className="pill pill-ink">{t('settings.default')}</span> : null}
                    {!profile.enabled ? <span className="pill pill-neutral">{t('settings.disabled')}</span> : null}
                  </div>
                  <p>{profileDescription(profile.description) || t('settings.noDescription')}</p>
                  <div className="model-card-meta">
                    <code title={commandOf(profile)}>
                      <IconTerminal2 size={13} />
                      <span className="truncate">{commandOf(profile)}</span>
                    </code>
                    {profile.env.length > 0 ? (
                      <span className="model-meta-chip" title={profile.env.map((e) => e.key).join(', ')}>
                        {t('settings.envCount', { count: profile.env.length })}
                      </span>
                    ) : null}
                    {profile.proxy ? (
                      <span className="model-meta-chip proxy" title={profile.proxy}>
                        {t('settings.proxy')} {proxyHost(profile.proxy)}
                      </span>
                    ) : (
                      <span className="model-meta-chip muted">{t('settings.noProxy')}</span>
                    )}
                    {visibleMeters.map(({ pool, meter }) => {
                      const percent = meterPercent(meter);
                      return (
                        <span
                          key={`${pool.poolId}-${meter.meterId}`}
                          className={cn('model-meta-chip quota', quotaStatusTone(meter, pool))}
                          title={`${quotaMeterLabel(meter)}${percent != null ? ` · ${formatPercent(percent, 1)}` : ''}${meter.resetsAt ? ` · ${formatResetAt(meter.resetsAt) ?? ''}` : ''}`}
                        >
                          {quotaWindowLabel(meter)}
                          {percent != null ? ` ${formatPercent(percent)}` : ''}
                        </span>
                      );
                    })}
                  </div>
                </div>

                <div className="model-card-actions">
                  <Tooltip label={profile.enabled ? t('settings.disable') : t('model.enable')} withArrow={false} offset={6}>
                    <span>
                      <Switch
                        checked={profile.enabled}
                        disabled={togglingId === profile.id}
                        onChange={(e) => void toggleEnabled(profile, e.currentTarget.checked)}
                        size="sm"
                        color="moss"
                        aria-label={t('settings.enable', { name: profile.name })}
                      />
                    </span>
                  </Tooltip>
                  <div className="model-concurrency" title={t('settings.concurrencyHint')}>
                    <span className="model-concurrency-label">{t('settings.concurrent')}</span>
                    <div className="model-concurrency-control">
                      <input
                        type="number"
                        className="model-concurrency-input"
                        min={1}
                        max={64}
                        step={1}
                        inputMode="numeric"
                        value={displayedConcurrency(profile)}
                        aria-label={t('settings.limitFor', { name: profile.name })}
                        onChange={(e) => {
                          const value = e.target.value;
                          setConcurrencyDrafts((prev) => ({ ...prev, [profile.id]: value }));
                        }}
                        onBlur={() => commitConcurrencyDraft(profile)}
                        onKeyDown={(e) => {
                          if (e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229) return;
                          if (e.key === 'Enter') {
                            e.currentTarget.blur();
                          } else if (e.key === 'Escape') {
                            clearConcurrencyDraft(profile.id);
                          }
                        }}
                        data-testid="model-concurrency-input"
                      />
                      <div className="model-concurrency-steps">
                        <button
                          type="button"
                          aria-label={t('settings.raiseLimit', { name: profile.name })}
                          onClick={() => stepConcurrency(profile, 1)}
                          data-testid="model-concurrency-up"
                        >
                          <IconChevronUp size={10} stroke={2.6} />
                        </button>
                        <button
                          type="button"
                          aria-label={t('settings.lowerLimit', { name: profile.name })}
                          onClick={() => stepConcurrency(profile, -1)}
                          data-testid="model-concurrency-down"
                        >
                          <IconChevronDown size={10} stroke={2.6} />
                        </button>
                      </div>
                    </div>
                  </div>
                  <button
                    type="button"
                    className="btn btn-soft btn-sm"
                    onClick={() => toggleUsage(profile)}
                    disabled={usageBusy}
                    data-testid="model-usage"
                  >
                    {usageBusy ? (
                      <IconLoader2 size={14} className="spin" />
                    ) : (
                      <IconChartBar size={14} />
                    )}
                    {usageBusy ? t('settings.fetching') : t('settings.usage')}
                  </button>
                  <button
                    type="button"
                    className="btn btn-soft btn-sm"
                    onClick={() => void runTest(profile)}
                    disabled={test?.loading}
                    data-testid="model-test"
                  >
                    {test?.loading ? (
                      <IconLoader2 size={14} className="spin" />
                    ) : (
                      <IconBolt size={14} />
                    )}
                    {test?.loading ? t('settings.connecting') : t('settings.test')}
                  </button>
                  <Menu position="bottom-end" offset={6} withinPortal transitionProps={{ transition: 'pop', duration: 120 }}>
                    <Menu.Target>
                      <button type="button" className="icon-btn" aria-label={t('settings.more')} data-testid="model-menu">
                        <IconDots size={18} />
                      </button>
                    </Menu.Target>
                    <Menu.Dropdown>
                      <Menu.Item
                        leftSection={<IconPencil size={15} />}
                        onClick={() => uiActions.openProfileModal(profile)}
                        data-testid="model-edit"
                      >
                        {t('settings.edit')}
                      </Menu.Item>
                      <Menu.Item leftSection={<IconCopy size={15} />} onClick={() => void copyCommand(profile)}>
                        {t('settings.copyCommand')}
                      </Menu.Item>
                      <Menu.Item
                        color="red"
                        leftSection={<IconTrash size={15} />}
                        disabled={data.profiles.length <= 1}
                        onClick={() => removeProfile(profile)}
                      >
                        {t('settings.delete')}
                      </Menu.Item>
                    </Menu.Dropdown>
                  </Menu>
                </div>
              </div>

              {panelOpen ? (
                <div className="model-usage-panel" data-testid="model-usage-panel">
                  <div className="model-usage-head">
                    <div>
                      <strong>{t('settings.quota')}</strong>
                      <span>
                        {quota
                          ? t('settings.updated', { time: formatRelativeTime(quota.updatedAt) })
                          : usageBusy
                            ? t('settings.readingQuota')
                            : t('settings.noQuota')}
                      </span>
                    </div>
                    <button
                      type="button"
                      className="icon-btn sm"
                      onClick={() => void refreshQuota(profile)}
                      disabled={usageBusy}
                      aria-label={t('settings.refresh')}
                      data-testid="model-usage-refresh"
                    >
                      {usageBusy ? <IconLoader2 size={15} className="spin" /> : <IconRefresh size={15} />}
                    </button>
                  </div>

                  {usageError ? <div className="model-usage-note error">{usageError}</div> : null}

                  {quota && quota.pools.length > 0 ? (
                    <div className="quota-pool-list">
                      {quota.pools.map((pool) => (
                        <div key={pool.poolId} className="quota-pool">
                          <div className="quota-pool-head">
                            <span className="quota-pool-title">{pool.label || pool.poolId}</span>
                            <span className={cn('quota-pool-state', pool.state ?? 'unknown')}>
                              {poolStateLabel(pool.state)}
                            </span>
                          </div>
                          {pool.meters.map((meter) => (
                            <QuotaMeterRow key={meter.meterId} meter={meter} pool={pool} />
                          ))}
                          {pool.description ? <p className="quota-pool-desc">{pool.description}</p> : null}
                        </div>
                      ))}
                    </div>
                  ) : !usageError && !usageBusy ? (
                    <div className="model-usage-note">
                      <Trans id="settings.quotaHint" values={{ status: <code>quota/status</code>, usage: <code>/usage</code> }} />
                    </div>
                  ) : null}

                  {localUsage ? (
                    <div className="model-usage-local">
                      <strong>{t('settings.localUsage')}</strong>
                      <div className="model-usage-local-grid">
                        <span>
                          <em>{t('settings.lastHours')}</em>
                          {formatUsageTotals(localUsage.last5h)}
                        </span>
                        <span>
                          <em>{t('settings.lastDays')}</em>
                          {formatUsageTotals(localUsage.last7d)}
                        </span>
                      </div>
                    </div>
                  ) : null}
                </div>
              ) : null}

              {test?.result ? (
                <div
                  className={cn('model-card-test', test.result.ok ? 'ok' : 'error')}
                  data-testid="model-test-result"
                >
                  {test.result.ok ? (
                    <>
                      <IconCircleCheck size={15} />
                      <span>
                        {t('settings.connected')} {test.result.agentInfo?.title || test.result.agentInfo?.name || profile.name}
                        {test.result.agentInfo?.version ? ` ${test.result.agentInfo.version}` : ''} {t('settings.protocol')}
                        {test.result.protocolVersion ?? 1} · {formatDuration(test.result.durationMs) || '—'}
                        {caps?.loadSession ? t('settings.resume') : ''}
                        {caps?.promptCapabilities?.image ? t('settings.images') : ''}
                      </span>
                    </>
                  ) : (
                    <>
                      <IconAlertTriangle size={15} />
                      <div>
                        <strong>{t('model.connectionFailed')}</strong>
                        <span>{test.result.error ? errorMessage(test.result.error) : t('settings.noHandshake')}</span>
                        {test.result.stderrTail ? <pre>{test.result.stderrTail}</pre> : null}
                      </div>
                    </>
                  )}
                </div>
              ) : null}
            </article>
          );
        })}
      </div>

      <div className="settings-tip">
        <IconInfoCircle size={16} />
        <div>
          <strong>{t('settings.aboutAgents')}</strong>
          <p>
            {t('settings.aboutAgentsInfo')}
          </p>
        </div>
      </div>
    </div>
  );
}

/* ------------------------------- appearance ------------------------------- */

function AppearanceTab() {
  const { locale, setLocale, followSystem, t } = useI18n();
  const { mode, setMode } = useAppearance();
  const modes = [
    { id: 'system', label: t('appearance.system'), icon: IconDeviceDesktop },
    { id: 'light', label: t('appearance.light'), icon: IconSun },
    { id: 'dark', label: t('appearance.dark'), icon: IconMoon },
  ] as const;

  return (
    <div className="settings-tab-body fade-up" data-testid="appearance-settings">
      <section className="settings-card">
        <div className="settings-card-head">
          <h3>{t('appearance.title')}</h3>
          <p>{t('appearance.description')}</p>
        </div>
        <div className="setting-row">
          <div className="setting-row-copy">
            <strong><label htmlFor="language-select">{t('appearance.language')}</label></strong>
            <span>{t('appearance.languageHint')}</span>
          </div>
          <div className="setting-row-control">
            <select
              className="appearance-language"
              id="language-select"
              data-testid="language-select"
              value={locale}
              onChange={(event) => {
                const next = event.currentTarget.value;
                if (isLocale(next)) setLocale(next);
              }}
            >
              {LOCALES.map((id) => <option key={id} lang={id} value={id}>{LOCALE_LABELS[id]}</option>)}
            </select>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-row-copy">
            <strong>{t('appearance.follow')}</strong>
          </div>
          <div className="setting-row-control">
            <Switch
              data-testid="language-system"
              aria-label={t('appearance.follow')}
              checked={followSystem}
              onChange={(event) => setLocale(event.currentTarget.checked ? null : locale)}
              size="sm"
              color="moss"
            />
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-row-copy">
            <strong>{t('appearance.theme')}</strong>
            <span>{t('appearance.themeHint')}</span>
          </div>
          <div className="setting-row-control">
            <div className="appearance-modes" role="group" aria-label={t('appearance.theme')}>
              {modes.map(({ id, label, icon: Icon }) => (
                <button
                  key={id}
                  type="button"
                  className="appearance-mode"
                  aria-pressed={mode === id}
                  data-testid={`theme-${id}`}
                  onClick={() => setMode(id)}
                >
                  <Icon size={16} aria-hidden />
                  <span>{label}</span>
                </button>
              ))}
            </div>
          </div>
        </div>
      </section>
    </div>
  );
}

/* -------------------------------- general tab ------------------------------ */

function GeneralTab({ data }: { data: AppData }) {
  const { t } = useI18n();
  const setAppData = useSetAppData();
  const settings = data.settings;
  const mod = isMacPlatform() ? '⌘' : 'Ctrl';

  const save = async (patch: Partial<Settings>) => {
    try {
      const next = await bridge.saveSettings({ ...settings, ...patch });
      setAppData(next);
    } catch (error) {
      notifications.show({ title: t('settings.saveFailed'), message: errorMessage(error), color: 'red' });
    }
  };

  const enabled = data.profiles.filter((p) => p.enabled);
  const modelOptions = (enabled.length ? enabled : data.profiles).map((p) => ({
    value: p.id,
    label: p.name,
  }));

  return (
    <div className="settings-tab-body fade-up">
      <section className="settings-card">
        <div className="settings-card-head">
          <h3>{t('settings.defaults')}</h3>
          <p>{t('settings.defaultHint')}</p>
        </div>

        <div className="setting-row">
          <div className="setting-row-copy">
            <strong>{t('settings.defaultModel')}</strong>
            <span>{t('settings.defaultAgent')}</span>
          </div>
          <div className="setting-row-control select-control">
            <Select
              className="nookmoor-select"
              aria-label={t('settings.defaultModel')}
              data={modelOptions}
              value={settings.defaultModelId ?? modelOptions[0]?.value ?? null}
              onChange={(value) => {
                if (value && value !== settings.defaultModelId) void save({ defaultModelId: value });
              }}
              allowDeselect={false}
              checkIconPosition="right"
              size="sm"
            />
          </div>
        </div>
      </section>

      <section className="settings-card">
        <div className="settings-card-head">
          <h3>{t('settings.notifications')}</h3>
          <p>{t('settings.notifyHint')}</p>
        </div>

        <div className="setting-row">
          <div className="setting-row-copy">
            <strong>
              <IconBell size={15} /> {t('settings.reminders')}
            </strong>
            <span>{t('settings.remindersHint')}</span>
          </div>
          <div className="setting-row-control">
            <Switch
              checked={settings.notifications}
              onChange={(e) => void save({ notifications: e.currentTarget.checked })}
              size="sm"
              color="moss"
              aria-label={t('settings.reminders')}
            />
          </div>
        </div>

        <div className="setting-row">
          <div className="setting-row-copy">
            <strong>{t('settings.openDetails')}</strong>
            <span>{t('settings.openDetailsHint')}</span>
          </div>
          <div className="setting-row-control">
            <Switch
              checked={settings.autoOpenTaskDetail}
              onChange={(e) => void save({ autoOpenTaskDetail: e.currentTarget.checked })}
              size="sm"
              color="moss"
              aria-label={t('settings.openDetails')}
            />
          </div>
        </div>
      </section>

      <div className="settings-tip">
        <IconKeyboard size={16} />
        <div>
          <strong>{t('common.tip')}</strong>
          <p>
            {t('settings.shortcuts', { shortcut: mod + ' + Enter' })}
          </p>
        </div>
      </div>
    </div>
  );
}

/* --------------------------------- about tab ------------------------------- */

function AboutTab({ data }: { data: AppData }) {
  const { t } = useI18n();
  const setAppData = useSetAppData();
  const navigate = useNavigate();
  const [copied, setCopied] = useState(false);

  const copyDir = async () => {
    try {
      await navigator.clipboard.writeText(data.meta.dataDir);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1400);
    } catch {
      // ignore
    }
  };

  const resetDemo = () => {
    uiActions.confirm({
      title: () => t('settings.resetQuestion'),
      message: () => t('settings.resetWarning'),
      confirmLabel: () => t('settings.reset'),
      tone: 'danger',
      onConfirm: async () => {
        try {
          const next = await bridge.resetDemo();
          clearAllDrafts();
          resetInputs();
          setAppData(next);
          notifications.show({ title: t('settings.resetDone'), message: t('settings.resetInfo'), color: 'green' });
          void navigate({ to: '/bots' });
        } catch (error) {
          notifications.show({ title: t('settings.resetFailed'), message: errorMessage(error), color: 'red' });
        }
      },
    });
  };

  return (
    <div className="settings-tab-body fade-up">
      <section className="about-hero">
        <BrandMark size={58} />
        <div className="about-hero-copy">
          <div className="about-hero-title">
            <h2>Nookmoor</h2>
            <span className="pill pill-lime">v{data.meta.version}</span>
          </div>
          <p>{t('about.description')}</p>
          <div className="about-tech">
            {['Tauri 2', 'React 19', 'Vite 8', 'Mantine 8', 'TanStack', 'ACP'].map((tech) => (
              <span key={tech}>{tech}</span>
            ))}
          </div>
        </div>
      </section>

      <section className="settings-card">
        <div className="settings-card-head">
          <h3>{t('about.runtimeInfo')}</h3>
          <p>{t('about.local')}</p>
        </div>

        <div className="about-info-row">
          <span className="about-info-icon">
            <IconServer size={16} />
          </span>
          <div>
            <strong>{t('about.runtime')}</strong>
            <span>{data.meta.desktop ? t('about.desktop') : t('about.browser')}</span>
          </div>
        </div>
        <div className="about-info-row">
          <span className="about-info-icon">
            <IconFolder size={16} />
          </span>
          <div className="about-info-grow">
            <strong>{t('about.storage')}</strong>
            <span className="mono">{data.meta.desktop ? shortenPath(data.meta.dataDir) : t('preview.storage')}</span>
          </div>
          <button type="button" className="btn btn-soft btn-sm" onClick={() => void copyDir()}>
            {copied ? <IconCheck size={14} /> : <IconCopy size={14} />}
            {copied ? t('common.copied') : t('about.copyPath')}
          </button>
        </div>
        <div className="about-info-row">
          <span className="about-info-icon">
            <IconShieldCheck size={16} />
          </span>
          <div>
            <strong>Agent Client Protocol</strong>
            <span>JSON-RPC over stdio · initialize / session/new / session/prompt / session/update / session/request_permission</span>
          </div>
        </div>
      </section>

      <section className="settings-card danger-card">
        <div className="settings-card-head">
          <h3>{t('settings.reset')}</h3>
          <p>{t('about.samples')}</p>
        </div>
        <div className="setting-row">
          <div className="setting-row-copy">
            <strong>{t('about.restart')}</strong>
            <span>{t('about.overwrite')}</span>
          </div>
          <div className="setting-row-control">
            <button type="button" className="btn btn-quiet-danger" onClick={resetDemo} data-testid="reset-demo">
              <IconRefresh size={15} /> {t('settings.reset')}
            </button>
          </div>
        </div>
      </section>

      <div className="about-foot">
        <BrandMark size={18} />
        <span>{t('about.footer')}</span>
        <span className="dot-sep" />
        <span>{t('about.tagline')}</span>
      </div>
    </div>
  );
}

/* --------------------------------- settings -------------------------------- */

export function SettingsPage() {
  const { t } = useI18n();
  const { data } = useAppData();
  const searchStr = useRouterState({ select: (s) => s.location.searchStr });
  const navigate = useNavigate();
  const tab = parseTab(searchStr);

  if (!data) return null;

  const setTab = (next: SettingsTab) => {
    if (next === tab) return;
    void navigate({ to: '/settings', search: { tab: next }, replace: true });
  };

  return (
    <div className="settings-page app-page" data-testid="settings-page">
      <div className="settings-head">
        <div className="settings-head-copy">
          <div className="eyebrow">{t('settings.eyebrow')}</div>
          <h1>{t('nav.settings')}</h1>
          <p>{t('settings.description')}</p>
        </div>
        <div className="settings-tabs" role="tablist" aria-label={t('settings.sections')}>
          {TABS.map((item) => (
            <button
              key={item.key}
              type="button"
              role="tab"
              aria-selected={tab === item.key}
              className={cn('settings-tab', tab === item.key && 'active')}
              onClick={() => setTab(item.key)}
              data-testid={`settings-tab-${item.key}`}
            >
              {item.icon}
              {item.label}
            </button>
          ))}
        </div>
      </div>

      <div className="settings-scroll">
        <div className="settings-inner">
          {tab === 'models' ? <ModelsTab data={data} /> : null}
          {tab === 'appearance' ? <AppearanceTab /> : null}
          {tab === 'general' ? <GeneralTab data={data} /> : null}
          {tab === 'about' ? <AboutTab data={data} /> : null}
        </div>
      </div>
    </div>
  );
}
