import { useI18n, Trans } from '../lib/i18n';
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
  const { t } = useI18n();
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
          <div className="eyebrow">{t('welcome.eyebrow')}</div>
          <h1>
            <Trans id="welcome.heading" values={{ bot: <em>Bot</em> }} />
          </h1>
          <p>
            {t('welcome.intro')}
          </p>
          <div className="bots-welcome-actions">
            <button type="button" className="btn btn-ink btn-lg" onClick={() => uiActions.openBotModal()} data-testid="welcome-new-bot">
              <IconPlus size={18} /> {t('nav.create')}
            </button>
            <span className="bots-welcome-hint">
              <BrandMark size={18} /> {t('welcome.local')}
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
              <span className="pill pill-done">{t('status.done')}</span>
              <span className="welcome-task-dots">···</span>
            </div>
            <strong>{t('welcome.sample')}</strong>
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
              <span>{t('welcome.result')}</span>
            </div>
          </div>
          <div className="welcome-bot-card b2">
            <span className="welcome-bot-avatar sky">🛠️</span>
            <div>
              <strong>Forge</strong>
              <span>aurora-web</span>
            </div>
            <span className="pill pill-approval">{t('status.approval')}</span>
          </div>
        </div>
      </div>

      <div className="bots-welcome-features">
        <div className="welcome-feature">
          <span className="welcome-feature-icon lime">
            <IconFolderBolt size={20} />
          </span>
          <h3>{t('welcome.memory')}</h3>
          <p>{t('welcome.memoryInfo')}</p>
        </div>
        <div className="welcome-feature">
          <span className="welcome-feature-icon sky">
            <IconCards size={20} />
          </span>
          <h3>{t('welcome.cards')}</h3>
          <p>{t('welcome.cardsInfo')}</p>
        </div>
        <div className="welcome-feature">
          <span className="welcome-feature-icon coral">
            <IconShieldCheck size={20} />
          </span>
          <h3>{t('welcome.acp')}</h3>
          <p>{t('welcome.acpInfo')}</p>
        </div>
      </div>
      <div className="bots-welcome-foot">
        <IconSparkles size={14} /> {t('welcome.localFooter')}
      </div>
    </div>
  );
}
