import { useI18n } from '../lib/i18n';
import { useState } from 'react';
import { useSelector } from '@tanstack/react-store';
import { Modal } from '@mantine/core';
import { IconAlertTriangle, IconLoader2 } from '@tabler/icons-react';
import { uiActions, uiStore } from '../lib/uiStore';

export function ConfirmDialog() {
  const { t } = useI18n();
  const confirm = useSelector(uiStore, (s) => s.confirm);
  const [busy, setBusy] = useState(false);

  if (!confirm) return null;
  const danger = (confirm.tone ?? 'default') === 'danger';

  const handleConfirm = async () => {
    if (busy) return;
    setBusy(true);
    try {
      await confirm.onConfirm();
      uiActions.closeConfirm();
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal
      opened={!!confirm}
      onClose={() => {
        if (!busy) uiActions.closeConfirm();
      }}
      centered
      size={430}
      radius={20}
      withCloseButton={false}
      padding={24}
      overlayProps={{ blur: 4 }}
      zIndex={4000}
    >
      <div className="confirm-dialog">
        <span className={`confirm-icon ${danger ? 'danger' : ''}`}>
          <IconAlertTriangle size={20} />
        </span>
        <h3>{confirm.title()}</h3>
        <p>{confirm.message()}</p>
        <div className="confirm-actions">
          <button
            type="button"
            className="btn btn-soft"
            onClick={() => uiActions.closeConfirm()}
            disabled={busy}
            data-testid="confirm-cancel"
          >
            {confirm.cancelLabel?.() ?? t('common.cancel')}
          </button>
          <button
            type="button"
            className={`btn ${danger ? 'btn-danger' : 'btn-ink'}`}
            onClick={() => void handleConfirm()}
            disabled={busy}
            data-testid="confirm-ok"
          >
            {busy ? <IconLoader2 size={15} className="spin" /> : null}
            {confirm.confirmLabel?.() ?? t('common.confirm')}
          </button>
        </div>
      </div>
    </Modal>
  );
}
