import { notifications } from '@mantine/notifications';
import type { LinkTarget } from './links';
import { bridge } from './bridge';

export async function openLinkTarget(target: LinkTarget): Promise<void> {
  try {
    if (target.kind === 'url') {
      await bridge.openUrl(target.url);
    } else {
      await bridge.openPath(target.path);
    }
  } catch (error) {
    notifications.show({
      title: target.kind === 'url' ? '无法打开链接' : '无法打开文件',
      message: error instanceof Error ? error.message : String(error),
      color: 'red',
    });
  }
}
