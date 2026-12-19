import { t, errorMessage } from './i18n';
import { useCallback } from 'react';
import { useComposerInput, type ComposerKey } from './useComposerInput';
import { notifications } from '@mantine/notifications';
import type { Attachment } from '../types';
import { bridge } from './bridge';

const MAX_ATTACHMENTS = 8;

export function useAttachments(key: ComposerKey) {
  const input = useComposerInput(key);
  const { setAttachments } = input;

  const append = useCallback((incoming: Attachment[]) => {
    if (incoming.length === 0) return;
    setAttachments((prev) => {
      const merged = [...prev];
      for (const item of incoming) {
        if (merged.length >= MAX_ATTACHMENTS) break;
        merged.push(item);
      }
      if (prev.length + incoming.length > MAX_ATTACHMENTS) {
        notifications.show({
          title: t('attachment.limit'),
          message: t('attachment.max', { count: MAX_ATTACHMENTS }),
          color: 'orange',
        });
      }
      return merged;
    });
  }, [setAttachments]);

  const addFromPicker = useCallback(async () => {
    try {
      const picked = await bridge.pickAttachments();
      append(picked);
    } catch (error) {
      notifications.show({
        title: t('attachment.failed'),
        message: errorMessage(error),
        color: 'red',
      });
    }
  }, [append]);

  const addFiles = useCallback(
    async (files: File[]) => {
      if (!files.length) return;
      try {
        const prepared = await Promise.all(files.map((file) => bridge.prepareFile(file)));
        append(prepared);
      } catch (error) {
        notifications.show({
          title: t('attachment.failed'),
          message: errorMessage(error),
          color: 'red',
        });
      }
    },
    [append],
  );

  const remove = useCallback((id: string) => {
    setAttachments((prev) => prev.filter((a) => a.id !== id));
  }, [setAttachments]);

  const clear = useCallback(() => setAttachments([]), [setAttachments]);

  return { ...input, addFromPicker, addFiles, remove, clear };
}
