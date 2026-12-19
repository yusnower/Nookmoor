import { t, errorMessage } from './i18n';
import { useEffect } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { notifications } from '@mantine/notifications';
import { bridge } from './bridge';
import { APP_QUERY_KEY } from './appData';
import { applyStreamEvent, clearDraft } from './streamStore';
import { truncate } from './format';
import type { AppData } from '../types';

/**
 * Single subscription point for ACP stream events.
 * Streaming deltas land in the TanStack stream store; turn completion refetches the
 * persisted snapshot before the draft is cleared so cards and threads never flicker.
 */
export function useAcpEventSync(): void {
  const queryClient = useQueryClient();

  useEffect(() => {
    const unsubscribe = bridge.subscribe((event) => {
      applyStreamEvent(event);

      const settings = queryClient.getQueryData<AppData>(APP_QUERY_KEY)?.settings;

      if (event.type === 'task_title_updated') {
        void queryClient.invalidateQueries({ queryKey: APP_QUERY_KEY });
        return;
      }

      if (event.type === 'permission_request') {
        if (document.hidden && settings?.notifications) {
          notifications.show({
            id: `permission-${event.request.requestId}`,
            title: t('notification.approve'),
            message: truncate(event.request.toolCall.title ?? t('notification.permission'), 90),
            color: 'orange',
            autoClose: false,
          });
        }
        return;
      }

      if (event.type !== 'turn_finished') return;

      void (async () => {
        try {
          await queryClient.invalidateQueries({ queryKey: APP_QUERY_KEY });
        } catch {
          // Query error state is rendered by the app shell.
        } finally {
          clearDraft(event.target, event.messageId);
        }

        const data = queryClient.getQueryData<AppData>(APP_QUERY_KEY);
        const currentSettings = data?.settings;
        if (event.error && !event.cancelled) {
          notifications.show({
            id: `turn-error-${event.target.kind}-${event.target.id}`,
            title: t('notification.failed'),
            message: truncate(errorMessage(event.error), 110),
            color: 'red',
          });
          return;
        }
        if (event.cancelled || !currentSettings?.notifications) return;

        if (event.target.kind === 'task') {
          const task = data?.tasks.find((t) => t.id === event.target.id);
          const bot = data?.bots.find((b) => b.id === task?.botId);
          notifications.show({
            id: `turn-done-${event.target.id}`,
            title: t('notification.review', { name: bot?.name ?? 'Bot' }),
            message: task?.title ? t('notification.reviewTitle', { title: task.title }) : t('notification.confirm'),
            color: 'green',
          });
        } else if (document.hidden) {
          notifications.show({
            id: `turn-done-${event.target.kind}-${event.target.id}`,
            title: t('notification.done'),
            message: event.target.kind === 'conversation' ? t('notification.newReply') : t('notification.botReply'),
            color: 'green',
          });
        }
      })();
    });

    return unsubscribe;
  }, [queryClient]);
}
