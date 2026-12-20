import { useI18n } from '../../lib/i18n';
import { Tooltip } from '@mantine/core';
import { IconRefresh } from '@tabler/icons-react';
import type { ProfileQuota } from '../../types';
import { cn } from '../../lib/format';
import {
  flattenQuotaMeters,
  formatQuotaReset,
  formatRemainingPercent,
  meterPercent,
  meterRemainingPercent,
  quotaMeterLabel,
  quotaMeterTone,
} from '../../lib/usage';
import { useTicker } from '../../lib/useTicker';

interface ComposerQuotaProps {
  profileId: string;
  profileQuotas?: Record<string, ProfileQuota>;
}

export function QuotaIndicator({ profileId, profileQuotas }: ComposerQuotaProps) {
  const { t } = useI18n();
  const quota = profileId ? profileQuotas?.[profileId] : undefined;
  const meters = quota
    ? flattenQuotaMeters(quota.pools)
        .map(({ pool, meter }) => {
          const used = meterPercent(meter);
          const remaining = meterRemainingPercent(meter, used);
          return { pool, meter, used, remaining };
        })
        .filter((entry): entry is typeof entry & { used: number; remaining: number } =>
          entry.used !== null && entry.remaining !== null,
        )
    : [];
  const now = useTicker(meters.length > 0, 30_000);
  if (!quota || meters.length === 0) return null;

  const primary = [...meters].sort((a, b) => b.used - a.used)[0];
  const remaining = primary.remaining;
  const tone = quotaMeterTone(primary.meter, primary.pool.state, remaining, now);
  const remainingText = t('quota.remaining', {
    amount: formatRemainingPercent(remaining),
    unit: '',
  });
  const reset = formatQuotaReset(primary.meter.resetsAt ?? undefined, now);
  const attribution = [primary.pool.label, quotaMeterLabel(primary.meter)]
    .filter(Boolean)
    .join(' · ');
  const ariaLabel = [
    t('quota.remainingAria', {
      label: attribution,
      percent: formatRemainingPercent(remaining),
    }),
    reset.full,
  ]
    .filter(Boolean)
    .join(' · ');
  const tooltip = (
    <div className="composer-quota-tip">
      {meters.map(({ pool, meter, remaining: value }) => {
        const entryReset = formatQuotaReset(meter.resetsAt ?? undefined, now);
        return (
          <div key={`${pool.poolId}-${meter.meterId}`} className="composer-quota-tip-row">
            <span>
              {pool.label ? `${pool.label} · ` : ''}
              {quotaMeterLabel(meter)}
            </span>
            <strong>
              {t('quota.remaining', { amount: formatRemainingPercent(value), unit: '' })}
            </strong>
            {entryReset.full ? <em>{entryReset.full}</em> : null}
          </div>
        );
      })}
    </div>
  );

  return (
    <Tooltip
      label={tooltip}
      withArrow={false}
      offset={8}
      multiline
      events={{ hover: true, focus: true, touch: false }}
    >
      <div
        className={cn('composer-quota', tone)}
        data-testid="composer-quota"
        data-profile-id={profileId}
        data-tone={tone}
        role="status"
        tabIndex={0}
        aria-label={ariaLabel}
      >
        <span className="composer-quota-value">{remainingText}</span>
        {reset.short ? (
          <span className="composer-quota-reset">
            <IconRefresh size={10} stroke={2.4} aria-hidden="true" />
            {reset.short}
          </span>
        ) : null}
        <span className="composer-quota-track" aria-hidden="true">
          <i style={{ width: `${remaining}%` }} />
        </span>
      </div>
    </Tooltip>
  );
}
