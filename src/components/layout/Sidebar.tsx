import { formatNumber, useI18n } from '../../lib/i18n';
import { useEffect, useState } from 'react';
import { useSelector } from '@tanstack/react-store';
import { Link, useNavigate, useRouterState } from '@tanstack/react-router';
import { Popover, Tooltip } from '@mantine/core';
import {
  IconChartBar,
  IconFolder,
  IconLoader2,
  IconMessage2,
  IconPlus,
  IconSettings,
  IconSparkles,
} from '@tabler/icons-react';
import type { AppData, Bot, Task } from '../../types';
import { bridge } from '../../lib/bridge';
import { useSetAppData } from '../../lib/appData';
import { streamStore, type StreamState } from '../../lib/streamStore';
import { uiActions } from '../../lib/uiStore';
import { cn, formatRelativeTime, projectNameFromPath } from '../../lib/format';
import {
  formatQuotaRemainingAmount,
  formatQuotaReset,
  formatRemainingPercent,
  meterRemainingPercent,
  quotaMeterLabel,
  quotaMeterTone,
  quotaWindowLabel,
} from '../../lib/usage';
import { isQuotaStale } from '../../lib/useQuotaRefresh';
import { useTicker } from '../../lib/useTicker';
import { BotAvatar } from '../BotAvatar';
import { BrandMark } from '../BrandMark';

interface SidebarProps {
  data: AppData;
}

function activityForBot(botId: string, tasks: Task[], drafts: StreamState['drafts']): 'running' | 'approval' | null {
  let running = false;
  for (const task of tasks) {
    if (task.botId !== botId) continue;
    const draft = drafts[`task:${task.id}`];
    if (draft?.running) {
      if (draft.permission) return 'approval';
      running = true;
      continue;
    }
    if (task.status === 'waiting_approval') return 'approval';
    if (task.status === 'running' || task.status === 'queued') running = true;
  }
  const chatDraft = drafts[`bot_chat:${botId}`];
  if (chatDraft?.running) {
    if (chatDraft.permission) return 'approval';
    running = true;
  }
  return running ? 'running' : null;
}

function BotNavItem({ bot, active, tab, tasks, drafts }: {
  bot: Bot;
  active: boolean;
  tab: 'chat' | 'tasks';
  tasks: Task[];
  drafts: StreamState['drafts'];
}) {
  const { t } = useI18n();
  const activity = activityForBot(bot.id, tasks, drafts);
  const waitApproval = activity === 'approval';
  return (
    <Link
      to="/bots/$botId"
      params={{ botId: bot.id }}
      search={{ tab: active ? tab : 'chat' }}
      className={cn('side-bot', active && 'active')}
      title={`${bot.name} · ${bot.projectPath}`}
    >
      <BotAvatar avatar={bot.avatar} accentKey={bot.accent} size={34} activity={activity} />
      <span className="side-bot-copy">
        <span className="side-bot-name">{bot.name}</span>
        <span className="side-bot-sub">
          <IconFolder size={11} stroke={2} />
          <span className="truncate">{projectNameFromPath(bot.projectPath)}</span>
        </span>
      </span>
      {waitApproval ? (
        <span className="side-bot-flag approval">{t('status.approval')}</span>
      ) : activity === 'running' ? (
        <span className="side-bot-pulse" aria-label={t('status.executing')} />
      ) : null}
    </Link>
  );
}

export function Sidebar({ data }: SidebarProps) {
  const { t } = useI18n();
  const navigate = useNavigate();
  const pathname = useRouterState({ select: (s) => s.location.pathname });
  const searchStr = useRouterState({ select: (s) => s.location.searchStr });
  const drafts = useSelector(streamStore, (s) => s.drafts);
  const setAppData = useSetAppData();
  const [quotaOpen, setQuotaOpen] = useState(false);
  const [quotaRefreshing, setQuotaRefreshing] = useState<Record<string, boolean>>({});
  const quotaNow = useTicker(quotaOpen, 30_000);
  const currentTab = new URLSearchParams(searchStr).get('tab') === 'tasks' ? 'tasks' : 'chat';

  useEffect(() => {
    if (!quotaOpen) return;
    const queue = data.profiles.filter((profile) => isQuotaStale(data.profileQuotas?.[profile.id]));
    if (queue.length === 0) return;
    let cancelled = false;
    const worker = async () => {
      for (;;) {
        const profile = queue.shift();
        if (!profile || cancelled) return;
        setQuotaRefreshing((prev) => ({ ...prev, [profile.id]: true }));
        try {
          const next = await bridge.refreshProfileQuota(profile.id);
          if (!cancelled) setAppData(next);
        } catch {
          // Quota lookups are best-effort; rows fall back to "暂无额度".
        } finally {
          if (!cancelled) {
            setQuotaRefreshing((prev) => {
              const copy = { ...prev };
              delete copy[profile.id];
              return copy;
            });
          }
        }
      }
    };
    void Promise.all([worker(), worker()]);
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [quotaOpen]);

  const anyQuotaRefreshing = Object.keys(quotaRefreshing).length > 0;

  const sortedConversations = [...data.conversations].sort(
    (a, b) => new Date(b.updatedAt).getTime() - new Date(a.updatedAt).getTime(),
  );
  const settingsActive = pathname.startsWith('/settings');
  const chatActive = pathname === '/chat';
  const botsActive = pathname === '/bots';

  return (
    <aside className="sidebar">
      <div className="sidebar-drag" data-tauri-drag-region />

      <div className="sidebar-brand">
        <Link to="/bots" className="brand-link" aria-label={t('nav.home')}>
          <BrandMark size={34} />
          <span className="brand-word">Nookmoor</span>
        </Link>
        <span className="brand-pill">ACP</span>
      </div>

      <div className="sidebar-scroll">
        <section className="side-section">
          <div className="side-section-head">
            <Link to="/bots" className={cn('side-section-title', botsActive && 'active')}>
              {t('nav.bots')}
              <span className="side-count">{formatNumber(data.bots.length)}</span>
            </Link>
            <Tooltip label={t('bot.new')} position="right" withArrow={false} offset={8}>
              <button
                type="button"
                className="side-add"
                aria-label={t('bot.new')}
                data-testid="new-bot-button"
                onClick={() => uiActions.openBotModal()}
              >
                <IconPlus size={15} stroke={2.2} />
              </button>
            </Tooltip>
          </div>

          <div className="side-bot-list">
            {data.bots.map((bot) => (
              <BotNavItem
                key={bot.id}
                bot={bot}
                active={pathname === `/bots/${bot.id}`}
                tab={currentTab}
                tasks={data.tasks}
                drafts={drafts}
              />
            ))}
            {data.bots.length === 0 ? (
              <button type="button" className="side-empty-action" onClick={() => uiActions.openBotModal()}>
                <IconPlus size={14} /> {t('nav.create')}
              </button>
            ) : null}
          </div>

        </section>

        <section className="side-section side-chats-section">
          <div className="side-section-head">
            <Link to="/chat" className={cn('side-section-title', chatActive && 'active')}>
              {t('nav.chats')}
              <span className="side-count">{formatNumber(data.conversations.length)}</span>
            </Link>
            <Tooltip label={t('nav.newChat')} position="right" withArrow={false} offset={8}>
              <button
                type="button"
                className="side-add"
                aria-label={t('nav.newChat')}
                onClick={() => navigate({ to: '/chat' })}
              >
                <IconPlus size={15} stroke={2.2} />
              </button>
            </Tooltip>
          </div>

          <div className="side-chat-list">
            {sortedConversations.map((conv) => {
              const active = pathname === `/chat/${conv.id}`;
              const streaming = !!drafts[`conversation:${conv.id}`]?.running;
              return (
                <Link
                  key={conv.id}
                  to="/chat/$conversationId"
                  params={{ conversationId: conv.id }}
                  className={cn('side-chat', active && 'active')}
                >
                  <span className={cn('side-chat-glyph', streaming && 'streaming')}>
                    {streaming ? <IconSparkles size={14} /> : <IconMessage2 size={14} />}
                  </span>
                  <span className="side-chat-title truncate">{conv.title || t('nav.newChat')}</span>
                  {streaming ? (
                    <span className="side-chat-live" aria-label={t('nav.generating')} />
                  ) : (
                    <span className="side-chat-time">{formatRelativeTime(conv.updatedAt)}</span>
                  )}
                </Link>
              );
            })}
            {data.conversations.length === 0 ? (
              <button type="button" className="side-empty-action" onClick={() => navigate({ to: '/chat' })}>
                <IconPlus size={14} /> {t('nav.startChat')}
              </button>
            ) : null}
          </div>
        </section>
      </div>

      <div className="sidebar-footer">
        <div className="side-foot-row">
          <Link to="/settings" search={{ tab: 'models' }} className={cn('side-settings', settingsActive && 'active')}>
            <IconSettings size={17} stroke={1.8} />
            <span>{t('nav.settings')}</span>
          </Link>
          <Popover
            opened={quotaOpen}
            onChange={setQuotaOpen}
            position="right-end"
            offset={10}
            width={320}
            shadow="md"
            withinPortal
            transitionProps={{ transition: 'pop', duration: 120 }}
          >
            <Popover.Target>
              <button
                type="button"
                className={cn('side-quota-btn', quotaOpen && 'active')}
                onClick={() => setQuotaOpen((open) => !open)}
                aria-label={t('nav.quotas')}
                data-testid="sidebar-quota-button"
              >
                {anyQuotaRefreshing ? (
                  <IconLoader2 size={14} className="spin" />
                ) : (
                  <IconChartBar size={14} />
                )}
                <span>{t('quota.title')}</span>
              </button>
            </Popover.Target>
            <Popover.Dropdown className="side-quota-pop" data-testid="sidebar-quota-popover">
              <div className="side-quota-list">
                {data.profiles.map((profile) => {
                  const quota = data.profileQuotas?.[profile.id];
                  const pools = (quota?.pools ?? []).filter((pool) => pool.meters.length > 0);
                  const refreshing = !!quotaRefreshing[profile.id];
                  const showPoolLabel = pools.length > 1;
                  return (
                    <div
                      key={profile.id}
                      className="side-quota-row"
                      data-testid={`sidebar-quota-${profile.id}`}
                    >
                      <span className="side-quota-name">{profile.name}</span>
                      <div className="side-quota-meters">
                        {pools.length > 0 ? (
                          pools.map((pool) => (
                            <div key={pool.poolId} className="side-quota-line">
                              {showPoolLabel && pool.label ? (
                                <span className="side-quota-pool">{pool.label}</span>
                              ) : null}
                              {pool.meters.map((meter) => {
                                const remaining = meterRemainingPercent(meter);
                                const tone = quotaMeterTone(meter, pool.state, remaining, quotaNow);
                                const reset = formatQuotaReset(meter.resetsAt ?? undefined, quotaNow);
                                const windowLabel = quotaWindowLabel(meter);
                                const attribution = [pool.label, quotaMeterLabel(meter)]
                                  .filter(Boolean)
                                  .join(' · ');
                                if (remaining === null) {
                                  const amount = formatQuotaRemainingAmount(meter) ?? quotaMeterLabel(meter);
                                  return (
                                    <span
                                      key={meter.meterId}
                                      className={cn('side-quota-meter', 'is-amount', tone)}
                                      data-testid="sidebar-quota-meter"
                                      data-meter-id={meter.meterId}
                                      data-profile-id={profile.id}
                                      data-tone={tone}
                                      title={`${attribution} · ${amount}${reset.full ? ` · ${reset.full}` : ''}`}
                                    >
                                      <span className="side-quota-window">{windowLabel}</span>
                                      <span className="side-quota-remaining">{amount}</span>
                                      <span className="side-quota-reset">{reset.compact ?? ''}</span>
                                    </span>
                                  );
                                }
                                const remainingPercent = formatRemainingPercent(remaining);
                                const remainingText = t('quota.remaining', {
                                  amount: remainingPercent,
                                  unit: '',
                                });
                                const title = [
                                  t('quota.remainingAria', {
                                    label: attribution,
                                    percent: remainingPercent,
                                  }),
                                  reset.full,
                                  tone === 'exceeded' ? t('quota.reached') : null,
                                ]
                                  .filter(Boolean)
                                  .join(' · ');
                                return (
                                  <span
                                    key={meter.meterId}
                                    className={cn('side-quota-meter', tone)}
                                    data-testid="sidebar-quota-meter"
                                    data-meter-id={meter.meterId}
                                    data-profile-id={profile.id}
                                    data-tone={tone}
                                    role="group"
                                    aria-label={title}
                                    title={title}
                                  >
                                    <span className="side-quota-window">{windowLabel}</span>
                                    <span className="side-quota-meter-track" aria-hidden="true">
                                      <i style={{ width: `${remaining}%` }} />
                                    </span>
                                    <span className="side-quota-remaining">{remainingText}</span>
                                    <span className="side-quota-reset">{reset.compact ?? ''}</span>
                                  </span>
                                );
                              })}
                            </div>
                          ))
                        ) : (
                          <span className="side-quota-empty">
                            {refreshing ? t('nav.reading') : t('nav.noQuota')}
                          </span>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            </Popover.Dropdown>
          </Popover>
        </div>
      </div>
    </aside>
  );
}
