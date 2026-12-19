import { useI18n } from '../lib/i18n';
import { useNavigate, useRouterState } from '@tanstack/react-router';
import { IconArrowLeft, IconFolderOpen } from '@tabler/icons-react';
import { BotHeader } from '../components/bots/BotHeader';
import { BotChatView } from '../components/bots/BotChatView';
import { TaskBoard } from '../components/bots/TaskBoard';
import { useAppData } from '../lib/appData';
import { cn } from '../lib/format';

export function BotPage() {
  const { t } = useI18n();
  const pathname = useRouterState({ select: (s) => s.location.pathname });
  const searchStr = useRouterState({ select: (s) => s.location.searchStr });
  const navigate = useNavigate();
  const { data } = useAppData();

  const segments = pathname.split('/').filter(Boolean);
  const botId = decodeURIComponent(segments[1] ?? '');
  const tab: 'chat' | 'tasks' = new URLSearchParams(searchStr).get('tab') === 'tasks' ? 'tasks' : 'chat';
  const bot = data?.bots.find((b) => b.id === botId);

  if (!data || !bot) {
    return (
      <div className="bot-missing app-page">
        <div className="bot-missing-art">
          <IconFolderOpen size={26} />
        </div>
        <h2>{t('bot.notFound')}</h2>
        <p>{t('bot.missing')}</p>
        <button type="button" className="btn btn-ink" onClick={() => void navigate({ to: '/bots' })}>
          <IconArrowLeft size={16} /> {t('nav.backBots')}
        </button>
      </div>
    );
  }

  const handleTabChange = (next: 'chat' | 'tasks') => {
    if (next === tab) return;
    void navigate({
      to: '/bots/$botId',
      params: { botId: bot.id },
      search: { tab: next },
      replace: true,
    });
  };

  return (
    <div className="bot-page app-page" data-testid="bot-page" data-bot-id={bot.id}>
      <BotHeader bot={bot} data={data} tab={tab} onTabChange={handleTabChange} />
      <div className="bot-content">
        <div className={cn('bot-view', tab === 'chat' && 'active')} aria-hidden={tab !== 'chat'}>
          <BotChatView key={`chat-${bot.id}`} bot={bot} data={data} />
        </div>
        <div className={cn('bot-view', tab === 'tasks' && 'active')} aria-hidden={tab !== 'tasks'}>
          <TaskBoard key={`tasks-${bot.id}`} bot={bot} data={data} />
        </div>
      </div>
    </div>
  );
}
