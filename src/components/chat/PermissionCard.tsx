import { useI18n, permissionLabel, errorMessage } from '../../lib/i18n';
import { useState } from 'react';
import {
  IconAlertTriangle,
  IconFileCode,
  IconLoader2,
  IconLock,
  IconShieldCheck,
  IconTerminal2,
} from '@tabler/icons-react';
import type { PermissionOption, PermissionRequestInfo } from '../../types';
import { cn, shortenPath, truncate } from '../../lib/format';
import { commandSummary } from './Activity';

export interface PermissionCardProps {
  request: PermissionRequestInfo;
  onAnswer: (requestId: string, optionId: string | null) => Promise<void> | void;
  className?: string;
}

function optionButtonClass(option: PermissionOption, primaryId: string | undefined): string {
  if (option.optionId === primaryId) return 'btn btn-ink btn-sm';
  if (option.kind.startsWith('reject')) return 'btn btn-ghost btn-sm perm-reject';
  return 'btn btn-soft btn-sm';
}

export function PermissionCard({ request, onAnswer, className }: PermissionCardProps) {
  const { t } = useI18n();
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const { toolCall, options } = request;
  const primary =
    options.find((o) => o.kind === 'allow_once') ?? options.find((o) => o.kind.startsWith('allow')) ?? options[0];
  const command = toolCall.kind === 'execute' ? commandSummary(toolCall.rawInput) : null;
  const extraInput =
    toolCall.rawInput && typeof toolCall.rawInput === 'object' && !command
      ? (() => {
          const raw = toolCall.rawInput as Record<string, unknown>;
          const summary = raw.summary ?? raw.description ?? raw.patch ?? raw.content;
          return typeof summary === 'string' ? truncate(summary, 140) : null;
        })()
      : null;

  const answer = async (option: PermissionOption | null) => {
    if (busy) return;
    const key = option?.optionId ?? '__cancel__';
    setBusy(key);
    setError(null);
    try {
      await onAnswer(request.requestId, option?.optionId ?? null);
    } catch (err) {
      setError(errorMessage(err));
      setBusy(null);
    }
  };

  return (
    <div className={cn('perm-card fade-up', className)} data-testid="permission-card">
      <div className="perm-card-top">
        <span className="perm-card-icon">
          <IconLock size={17} stroke={2} />
        </span>
        <div className="perm-card-heading">
          <div className="perm-card-eyebrow">
            <span>{t('permission.required')}</span>
            <span className="perm-card-wait">
              <span className="perm-card-wait-dot" /> {t('permission.waiting')}
            </span>
          </div>
          <div className="perm-card-title">{toolCall.title || t('permission.request')}</div>
        </div>
      </div>

      {(toolCall.locations?.length ?? 0) > 0 || command || extraInput ? (
        <div className="perm-card-details">
          {toolCall.locations?.map((loc, i) => (
            <div key={`${loc.path}-${i}`} className="perm-card-file" title={loc.path}>
              <IconFileCode size={14} />
              <span className="truncate">{shortenPath(loc.path)}</span>
            </div>
          ))}
          {command ? (
            <div className="perm-card-command" title={command}>
              <IconTerminal2 size={14} />
              <code>$ {truncate(command, 120)}</code>
            </div>
          ) : null}
          {extraInput ? (
            <div className="perm-card-command">
              <IconFileCode size={14} />
              <code>{extraInput}</code>
            </div>
          ) : null}
        </div>
      ) : null}

      {error ? (
        <div className="perm-card-error">
          <IconAlertTriangle size={14} /> {error}
        </div>
      ) : null}

      <div className="perm-card-actions">
        <div className="perm-card-options">
          {options.map((option) => (
            <button
              key={option.optionId}
              type="button"
              className={optionButtonClass(option, primary?.optionId)}
              disabled={!!busy}
              onClick={() => void answer(option)}
              data-testid="permission-option"
              data-option-kind={option.kind}
              data-option-id={option.optionId}
            >
              {busy === option.optionId ? (
                <IconLoader2 size={14} className="spin" />
              ) : option.optionId === primary?.optionId ? (
                <IconShieldCheck size={15} />
              ) : null}
              {permissionLabel(option.name)}
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}
