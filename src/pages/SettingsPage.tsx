import { useState, type ReactNode } from 'react';
import { useNavigate, useRouterState } from '@tanstack/react-router';
import { Menu, Select, Switch, Tooltip } from '@mantine/core';
import { notifications } from '@mantine/notifications';
import {
  IconAdjustmentsHorizontal,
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

type SettingsTab = 'models' | 'general' | 'about';

const TABS: Array<{ key: SettingsTab; label: string; icon: ReactNode }> = [
  { key: 'models', label: '模型与代理', icon: <IconCpu size={16} /> },
  { key: 'general', label: '通用', icon: <IconAdjustmentsHorizontal size={16} /> },
  { key: 'about', label: '关于', icon: <IconInfoCircle size={16} /> },
];

function parseTab(searchStr: string): SettingsTab {
  const value = new URLSearchParams(searchStr).get('tab');
  return value === 'general' || value === 'about' ? value : 'models';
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
  if (state === 'available') return '可用';
  if (state === 'exhausted') return '已用尽';
  if (state === 'unavailable') return '不可用';
  return state ?? '未知';
}

function QuotaMeterRow({ meter, pool }: { meter: QuotaMeter; pool: QuotaPool }) {
  const percent = meterPercent(meter);
  const tone = quotaStatusTone(meter, pool);
  const reset = formatResetAt(meter.resetsAt);
  const amount = formatQuotaAmount(meter);
  return (
    <div className="quota-meter" data-testid="quota-meter">
      <div className="quota-meter-head">
        <span className="quota-meter-label">{quotaMeterLabel(meter)}</span>
        <span className={cn('quota-meter-value', tone)}>
          {percent != null ? `${Math.round(percent * 10) / 10}%` : amount || '—'}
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
          {tone === 'exceeded' ? <span className="quota-meter-exceeded">已达限额</span> : null}
        </div>
      ) : null}
    </div>
  );
}

function ModelsTab({ data }: { data: AppData }) {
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
          title: '更新并发上限失败',
          message: error instanceof Error ? error.message : String(error),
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
        [profile.id]: error instanceof Error ? error.message : String(error),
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
          result: { ok: false, durationMs: 0, error: error instanceof Error ? error.message : String(error) },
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
      notifications.show({ title: '更新模型失败', message: String(error), color: 'red' });
    } finally {
      setTogglingId(null);
    }
  };

  const removeProfile = (profile: AgentProfile) => {
    uiActions.confirm({
      title: `删除模型「${profile.name}」？`,
      message: '引用它的 Bot 与对话会自动切换到其他可用模型，已有的聊天与任务记录会保留。',
      confirmLabel: '删除模型',
      tone: 'danger',
      onConfirm: async () => {
        try {
          const next = await bridge.deleteProfile(profile.id);
          setAppData(next);
          notifications.show({ title: '模型已删除', message: profile.name, color: 'green' });
        } catch (error) {
          notifications.show({ title: '删除模型失败', message: String(error), color: 'red' });
        }
      },
    });
  };

  const copyCommand = async (profile: AgentProfile) => {
    try {
      await navigator.clipboard.writeText(commandOf(profile));
      notifications.show({ title: '已复制启动命令', message: commandOf(profile), color: 'green' });
    } catch {
      notifications.show({ title: '复制失败', message: '当前环境不支持剪贴板写入', color: 'red' });
    }
  };

  return (
    <div className="settings-tab-body fade-up">
      <section className="acp-intro">
        <div className="acp-intro-copy">
          <div className="acp-intro-eyebrow">
            <span className="acp-intro-dot" /> AGENT CLIENT PROTOCOL
          </div>
          <h2>模型能力，全部来自 ACP 代理。</h2>
          <p>
            Nookmoor 自身不内置模型。每个模型都是通过 ACP 协议连接的一个本地 Agent 代理：配置启动命令、参数、环境变量与网络代理，剩下的交给 Nookmoor。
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
              <span>ACP Client</span>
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
            <span className="acp-flow-agent more">+ 任意 ACP Agent</span>
          </div>
        </div>
      </section>

      <div className="settings-section-head">
        <div>
          <h3>已配置的模型</h3>
          <p>{data.profiles.length} 个 ACP 代理 · 每个模型都可以设置独立的启动参数、环境变量与网络代理</p>
        </div>
        <button type="button" className="btn btn-ink" onClick={() => uiActions.openProfileModal()} data-testid="add-model">
          <IconPlus size={16} /> 添加模型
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
                    {isDefault ? <span className="pill pill-ink">默认</span> : null}
                    {!profile.enabled ? <span className="pill pill-neutral">已停用</span> : null}
                  </div>
                  <p>{profile.description || '未填写简介。'}</p>
                  <div className="model-card-meta">
                    <code title={commandOf(profile)}>
                      <IconTerminal2 size={13} />
                      <span className="truncate">{commandOf(profile)}</span>
                    </code>
                    {profile.env.length > 0 ? (
                      <span className="model-meta-chip" title={profile.env.map((e) => e.key).join(', ')}>
                        {profile.env.length} 个环境变量
                      </span>
                    ) : null}
                    {profile.proxy ? (
                      <span className="model-meta-chip proxy" title={profile.proxy}>
                        代理 · {proxyHost(profile.proxy)}
                      </span>
                    ) : (
                      <span className="model-meta-chip muted">未设置代理</span>
                    )}
                    {visibleMeters.map(({ pool, meter }) => {
                      const percent = meterPercent(meter);
                      return (
                        <span
                          key={`${pool.poolId}-${meter.meterId}`}
                          className={cn('model-meta-chip quota', quotaStatusTone(meter, pool))}
                          title={`${quotaMeterLabel(meter)}${percent != null ? ` · ${Math.round(percent * 10) / 10}%` : ''}${meter.resetsAt ? ` · ${formatResetAt(meter.resetsAt) ?? ''}` : ''}`}
                        >
                          {quotaWindowLabel(meter)}
                          {percent != null ? ` ${Math.round(percent)}%` : ''}
                        </span>
                      );
                    })}
                  </div>
                </div>

                <div className="model-card-actions">
                  <Tooltip label={profile.enabled ? '停用此模型' : '启用此模型'} withArrow={false} offset={6}>
                    <span>
                      <Switch
                        checked={profile.enabled}
                        disabled={togglingId === profile.id}
                        onChange={(e) => void toggleEnabled(profile, e.currentTarget.checked)}
                        size="sm"
                        color="moss"
                        aria-label={`启用 ${profile.name}`}
                      />
                    </span>
                  </Tooltip>
                  <div className="model-concurrency" title="同一 Agent 同时运行的最大轮次数（1–64）">
                    <span className="model-concurrency-label">并发</span>
                    <div className="model-concurrency-control">
                      <input
                        type="number"
                        className="model-concurrency-input"
                        min={1}
                        max={64}
                        step={1}
                        inputMode="numeric"
                        value={displayedConcurrency(profile)}
                        aria-label={`${profile.name} 并发上限`}
                        onChange={(e) => {
                          const value = e.target.value;
                          setConcurrencyDrafts((prev) => ({ ...prev, [profile.id]: value }));
                        }}
                        onBlur={() => commitConcurrencyDraft(profile)}
                        onKeyDown={(e) => {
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
                          aria-label={`增加 ${profile.name} 的并发上限`}
                          onClick={() => stepConcurrency(profile, 1)}
                          data-testid="model-concurrency-up"
                        >
                          <IconChevronUp size={10} stroke={2.6} />
                        </button>
                        <button
                          type="button"
                          aria-label={`减少 ${profile.name} 的并发上限`}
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
                    {usageBusy ? '读取…' : '用量'}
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
                    {test?.loading ? '握手…' : '测试'}
                  </button>
                  <Menu position="bottom-end" offset={6} withinPortal transitionProps={{ transition: 'pop', duration: 120 }}>
                    <Menu.Target>
                      <button type="button" className="icon-btn" aria-label="更多模型操作" data-testid="model-menu">
                        <IconDots size={18} />
                      </button>
                    </Menu.Target>
                    <Menu.Dropdown>
                      <Menu.Item
                        leftSection={<IconPencil size={15} />}
                        onClick={() => uiActions.openProfileModal(profile)}
                        data-testid="model-edit"
                      >
                        编辑模型
                      </Menu.Item>
                      <Menu.Item leftSection={<IconCopy size={15} />} onClick={() => void copyCommand(profile)}>
                        复制启动命令
                      </Menu.Item>
                      <Menu.Item
                        color="red"
                        leftSection={<IconTrash size={15} />}
                        disabled={data.profiles.length <= 1}
                        onClick={() => removeProfile(profile)}
                      >
                        删除模型
                      </Menu.Item>
                    </Menu.Dropdown>
                  </Menu>
                </div>
              </div>

              {panelOpen ? (
                <div className="model-usage-panel" data-testid="model-usage-panel">
                  <div className="model-usage-head">
                    <div>
                      <strong>账户额度与用量</strong>
                      <span>
                        {quota
                          ? `更新于 ${formatRelativeTime(quota.updatedAt)}`
                          : usageBusy
                            ? '正在读取账户额度…'
                            : '尚未获取账户额度'}
                      </span>
                    </div>
                    <button
                      type="button"
                      className="icon-btn sm"
                      onClick={() => void refreshQuota(profile)}
                      disabled={usageBusy}
                      aria-label="刷新额度"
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
                      未获取到该 Agent 的账户额度。请确认对应 CLI 已登录；Codex / Claude Code 通过 ACP <code>quota/status</code> 读取，OpenCode / Kimi Code / MiniMax Code / 反重力通过各自 <code>/usage</code> 限额接口读取。
                    </div>
                  ) : null}

                  {localUsage ? (
                    <div className="model-usage-local">
                      <strong>本地会话 token 用量</strong>
                      <div className="model-usage-local-grid">
                        <span>
                          <em>近 5 小时</em>
                          {formatUsageTotals(localUsage.last5h)}
                        </span>
                        <span>
                          <em>近 7 天</em>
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
                        连接正常 · {test.result.agentInfo?.title || test.result.agentInfo?.name || profile.name}
                        {test.result.agentInfo?.version ? ` ${test.result.agentInfo.version}` : ''} · 协议 v
                        {test.result.protocolVersion ?? 1} · {formatDuration(test.result.durationMs) || '—'}
                        {caps?.loadSession ? ' · 可恢复会话' : ''}
                        {caps?.promptCapabilities?.image ? ' · 支持图片' : ''}
                      </span>
                    </>
                  ) : (
                    <>
                      <IconAlertTriangle size={15} />
                      <div>
                        <strong>连接失败</strong>
                        <span>{test.result.error || '无法完成 ACP 握手'}</span>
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
          <strong>关于「代理」</strong>
          <p>
            这里的每个模型本身就是一个 ACP Agent 代理。你可以在编辑面板里为它单独设置启动命令、环境变量和网络代理；任何实现 ACP stdio
            协议的可执行程序都可以接入 Nookmoor。
          </p>
        </div>
      </div>
    </div>
  );
}

/* -------------------------------- general tab ------------------------------ */

function GeneralTab({ data }: { data: AppData }) {
  const setAppData = useSetAppData();
  const settings = data.settings;
  const mod = isMacPlatform() ? '⌘' : 'Ctrl';

  const save = async (patch: Partial<Settings>) => {
    try {
      const next = await bridge.saveSettings({ ...settings, ...patch });
      setAppData(next);
    } catch (error) {
      notifications.show({ title: '保存设置失败', message: String(error), color: 'red' });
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
          <h3>默认行为</h3>
          <p>新建对话、Bot 或未指定模型时使用的默认选项。</p>
        </div>

        <div className="setting-row">
          <div className="setting-row-copy">
            <strong>默认模型</strong>
            <span>对话与任务在未单独选择时使用这个 ACP 代理。</span>
          </div>
          <div className="setting-row-control select-control">
            <Select
              className="nookmoor-select"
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
          <h3>通知与详情</h3>
          <p>决定 Nookmoor 在什么时候打扰你，以及任务结果的呈现方式。</p>
        </div>

        <div className="setting-row">
          <div className="setting-row-copy">
            <strong>
              <IconBell size={15} /> 完成与授权提醒
            </strong>
            <span>任务完成、后台回复完成，或有操作等待授权时在应用内提醒。</span>
          </div>
          <div className="setting-row-control">
            <Switch
              checked={settings.notifications}
              onChange={(e) => void save({ notifications: e.currentTarget.checked })}
              size="sm"
              color="moss"
              aria-label="完成与授权提醒"
            />
          </div>
        </div>

        <div className="setting-row">
          <div className="setting-row-copy">
            <strong>派发任务后自动打开详情</strong>
            <span>默认只在卡片中看结果；打开后每次派发都会展开任务详情抽屉。</span>
          </div>
          <div className="setting-row-control">
            <Switch
              checked={settings.autoOpenTaskDetail}
              onChange={(e) => void save({ autoOpenTaskDetail: e.currentTarget.checked })}
              size="sm"
              color="moss"
              aria-label="派发任务后自动打开详情"
            />
          </div>
        </div>
      </section>

      <div className="settings-tip">
        <IconKeyboard size={16} />
        <div>
          <strong>小提示</strong>
          <p>
            所有输入框按 Enter 只换行，不会自动发送或确认；按 {mod} + Enter 可以快速发送消息或派发任务。所有输入框都支持拖入文件作为附件。
          </p>
        </div>
      </div>
    </div>
  );
}

/* --------------------------------- about tab ------------------------------- */

function AboutTab({ data }: { data: AppData }) {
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
      title: '重置为演示数据？',
      message: '当前的 Bot、任务卡片、对话与模型配置都会被示例数据覆盖，且无法恢复。本地项目目录中的文件不会被修改。',
      confirmLabel: '重置演示数据',
      tone: 'danger',
      onConfirm: async () => {
        try {
          const next = await bridge.resetDemo();
          clearAllDrafts();
          setAppData(next);
          notifications.show({ title: '已重置为演示数据', message: '可以重新体验 Bots、任务卡片与对话。', color: 'green' });
          void navigate({ to: '/bots' });
        } catch (error) {
          notifications.show({ title: '重置失败', message: String(error), color: 'red' });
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
          <p>为本地项目而生的 ACP Bot 工作台。每个 Bot 绑定一个项目作为长期记忆，聊天用来查资料、做判断，任务面板把要执行的事变成一张只交付结果的卡片。</p>
          <div className="about-tech">
            {['Tauri 2', 'React 19', 'Vite 8', 'Mantine 8', 'TanStack', 'ACP'].map((tech) => (
              <span key={tech}>{tech}</span>
            ))}
          </div>
        </div>
      </section>

      <section className="settings-card">
        <div className="settings-card-head">
          <h3>运行信息</h3>
          <p>数据与模型能力都留在本地。</p>
        </div>

        <div className="about-info-row">
          <span className="about-info-icon">
            <IconServer size={16} />
          </span>
          <div>
            <strong>运行环境</strong>
            <span>{data.meta.desktop ? 'Tauri 桌面端 · 真实启动本地 ACP 进程' : '浏览器预览 · 由内置演示引擎模拟 ACP 会话与权限流程'}</span>
          </div>
        </div>
        <div className="about-info-row">
          <span className="about-info-icon">
            <IconFolder size={16} />
          </span>
          <div className="about-info-grow">
            <strong>数据存储位置</strong>
            <span className="mono">{shortenPath(data.meta.dataDir)}</span>
          </div>
          <button type="button" className="btn btn-soft btn-sm" onClick={() => void copyDir()}>
            {copied ? <IconCheck size={14} /> : <IconCopy size={14} />}
            {copied ? '已复制' : '复制路径'}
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
          <h3>重置演示数据</h3>
          <p>恢复初始的 3 个示例 Bot、示例任务卡片、对话与 4 个真实 ACP 模型配置（OpenCode、Codex、Claude Code、Gemini CLI）。</p>
        </div>
        <div className="setting-row">
          <div className="setting-row-copy">
            <strong>重新开始</strong>
            <span>当前所有数据会被覆盖；本地项目目录中的文件不会受到影响。</span>
          </div>
          <div className="setting-row-control">
            <button type="button" className="btn btn-quiet-danger" onClick={resetDemo} data-testid="reset-demo">
              <IconRefresh size={15} /> 重置演示数据
            </button>
          </div>
        </div>
      </section>

      <div className="about-foot">
        <BrandMark size={18} />
        <span>Nookmoor · 本地优先的 ACP Bot 工作台</span>
        <span className="dot-sep" />
        <span>为项目记忆而设计</span>
      </div>
    </div>
  );
}

/* --------------------------------- settings -------------------------------- */

export function SettingsPage() {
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
          <div className="eyebrow">SETTINGS</div>
          <h1>设置</h1>
          <p>配置通过 ACP 协议连接的模型代理，以及 Nookmoor 的使用偏好。</p>
        </div>
        <div className="settings-tabs" role="tablist" aria-label="设置分区">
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
          {tab === 'general' ? <GeneralTab data={data} /> : null}
          {tab === 'about' ? <AboutTab data={data} /> : null}
        </div>
      </div>
    </div>
  );
}
