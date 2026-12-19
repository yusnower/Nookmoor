import { useI18n } from '../lib/i18n';
import { useNavigate } from '@tanstack/react-router';
import { IconArrowLeft } from '@tabler/icons-react';

export function NotFoundPage() {
  const { t } = useI18n();
  const navigate = useNavigate();
  return (
    <div className="bot-missing app-page">
      <div className="bot-missing-art">404</div>
      <h2>{t('missing.title')}</h2>
      <p>{t('missing.info')}</p>
      <button type="button" className="btn btn-ink" onClick={() => void navigate({ to: '/bots' })}>
        <IconArrowLeft size={16} /> {t('nav.backBots')}
      </button>
    </div>
  );
}
