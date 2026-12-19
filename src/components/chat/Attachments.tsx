import { useI18n } from '../../lib/i18n';
import { IconFile, IconFileText, IconPhoto, IconX } from '@tabler/icons-react';
import type { Attachment } from '../../types';
import { cn, formatFileSize } from '../../lib/format';

export function AttachmentChip({
  attachment,
  onRemove,
  tone = 'light',
}: {
  attachment: Attachment;
  onRemove?: (id: string) => void;
  tone?: 'light' | 'on-dark';
}) {
  const { t } = useI18n();
  const icon =
    attachment.kind === 'image' ? (
      <IconPhoto size={15} />
    ) : attachment.kind === 'text' ? (
      <IconFileText size={15} />
    ) : (
      <IconFile size={15} />
    );

  return (
    <span className={cn('att-chip', `tone-${tone}`, `kind-${attachment.kind}`)} title={attachment.name}>
      <span className="att-thumb">
        {attachment.kind === 'image' && attachment.dataUrl ? (
          <img src={attachment.dataUrl} alt={attachment.name} />
        ) : (
          icon
        )}
      </span>
      <span className="att-copy">
        <span className="att-name truncate">{attachment.name}</span>
        <span className="att-size">{formatFileSize(attachment.size)}</span>
      </span>
      {onRemove ? (
        <button
          type="button"
          className="att-remove"
          aria-label={t('attachment.remove', { name: attachment.name })}
          onClick={(e) => {
            e.stopPropagation();
            onRemove(attachment.id);
          }}
        >
          <IconX size={12} stroke={2.4} />
        </button>
      ) : null}
    </span>
  );
}

export function AttachmentRow({
  attachments,
  onRemove,
  tone = 'light',
  align = 'left',
}: {
  attachments?: Attachment[];
  onRemove?: (id: string) => void;
  tone?: 'light' | 'on-dark';
  align?: 'left' | 'right';
}) {
  if (!attachments?.length) return null;
  return (
    <div className={cn('att-row', align === 'right' && 'align-right', `tone-${tone}`)}>
      {attachments.map((att) => (
        <AttachmentChip key={att.id} attachment={att} onRemove={onRemove} tone={tone} />
      ))}
    </div>
  );
}
