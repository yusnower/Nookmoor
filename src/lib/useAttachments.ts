import { useCallback, useState } from 'react';
import { notifications } from '@mantine/notifications';
import type { Attachment } from '../types';
import { bridge } from './bridge';

const MAX_ATTACHMENTS = 8;

export function useAttachments() {
  const [attachments, setAttachments] = useState<Attachment[]>([]);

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
          title: '附件数量已达上限',
          message: `每次最多添加 ${MAX_ATTACHMENTS} 个附件。`,
          color: 'orange',
        });
      }
      return merged;
    });
  }, []);

  const addFromPicker = useCallback(async () => {
    try {
      const picked = await bridge.pickAttachments();
      append(picked);
    } catch (error) {
      notifications.show({
        title: '添加附件失败',
        message: error instanceof Error ? error.message : String(error),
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
          title: '添加附件失败',
          message: error instanceof Error ? error.message : String(error),
          color: 'red',
        });
      }
    },
    [append],
  );

  const remove = useCallback((id: string) => {
    setAttachments((prev) => prev.filter((a) => a.id !== id));
  }, []);

  const clear = useCallback(() => setAttachments([]), []);

  return { attachments, addFromPicker, addFiles, remove, clear, setAttachments };
}
