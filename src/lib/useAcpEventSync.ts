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
            title: '有一个操作等待你的确认',
            message: truncate(event.request.toolCall.title ?? 'Agent 请求权限', 90),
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
            title: '执行没有完成',
            message: truncate(event.error, 110),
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
            title: `${bot?.name ?? 'Bot'} 的任务待验收`,
            message: task?.title ? `${task.title} · 请检查结果后确认完成` : '请检查结果后确认完成',
            color: 'green',
          });
        } else if (document.hidden) {
          notifications.show({
            id: `turn-done-${event.target.kind}-${event.target.id}`,
            title: '回复已完成',
            message: event.target.kind === 'conversation' ? '对话有了新的回复' : 'Bot 回复了你',
            color: 'green',
          });
        }
      })();
    });

    return unsubscribe;
  }, [queryClient]);
}
