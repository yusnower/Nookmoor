import { errorMessage, useI18n } from '../../lib/i18n';
import { useEffect } from 'react';
import { Outlet } from '@tanstack/react-router';
import { IconRefresh } from '@tabler/icons-react';
import { Sidebar } from './Sidebar';
import { BrandMark } from '../BrandMark';
import { useAppData } from '../../lib/appData';
import { useAcpEventSync } from '../../lib/useAcpEventSync';
import { isTauriRuntime } from '../../lib/bridge';
import { BotFormModal } from '../bots/BotFormModal';
import { TaskDetailDrawer } from '../bots/TaskDetailDrawer';
import { ModelFormModal } from '../settings/ModelFormModal';
import { ConfirmDialog } from '../ConfirmDialog';

export function AppShell() {
  const { t } = useI18n();
  const { data, isLoading, isError, error, refetch } = useAppData();
  useAcpEventSync();

  useEffect(() => {
    document.documentElement.classList.toggle('is-tauri', isTauriRuntime());
  }, []);

  if (isLoading) {
    return (
      <div className="app-loading">
        <BrandMark size={54} />
        <div className="app-loading-copy">
          <strong>Nookmoor</strong>
          <span>{t('shell.loading')}</span>
        </div>
        <div className="loading-bar" />
      </div>
    );
  }

  if (isError || !data) {
    return (
      <div className="app-error">
        <div className="app-error-card">
          <BrandMark size={44} />
          <h2>{t('shell.failed')}</h2>
          <p>{error ? errorMessage(error) : t('common.unknownError')}</p>
          <button type="button" className="btn btn-ink" onClick={() => void refetch()}>
            <IconRefresh size={16} /> {t('common.reload')}
          </button>
        </div>
      </div>
    );
  }

  return (
    <div className="app-shell">
      <Sidebar data={data} />
      <main className="app-main">
        <div className="drag-strip" data-tauri-drag-region />
        <Outlet />
      </main>
      <BotFormModal />
      <TaskDetailDrawer />
      <ModelFormModal />
      <ConfirmDialog />
    </div>
  );
}
