import { t, errorMessage } from './i18n';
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
      title: target.kind === 'url' ? t('error.link') : t('error.file'),
      message: errorMessage(error),
      color: 'red',
    });
  }
}
