import { formatPercent, useI18n } from '../../lib/i18n';
import { Tooltip } from '@mantine/core';
import type { ProfileQuota } from '../../types';
import { cn } from '../../lib/format';
import { flattenQuotaMeters, formatResetAt, meterPercent, quotaMeterLabel, quotaWindowLabel } from '../../lib/usage';

interface ComposerQuotaProps {
  profileId: string;
  profileQuotas?: Record<string, ProfileQuota>;
}

function quotaTone(meterStatus: string | null | undefined, poolState: string | null | undefined, percent: number) {
  if (meterStatus === 'exceeded' || poolState === 'exhausted' || percent >= 100) return 'exceeded';
  if (meterStatus === 'warning' || percent >= 80) return 'warning';
  return 'ok';
}

export function QuotaIndicator({ profileId, profileQuotas }: ComposerQuotaProps) {
  const { t } = useI18n();
  const quota = profileId ? profileQuotas?.[profileId] : undefined;
  if (!quota) return null;

  const meters = flattenQuotaMeters(quota.pools)
    .map(({ pool, meter }) => ({ pool, meter, percent: meterPercent(meter) }))
    .filter((entry): entry is typeof entry & { percent: number } => entry.percent !== null);
  if (meters.length === 0) return null;

  const primary = [...meters].sort((a, b) => b.percent - a.percent)[0];
  const percent = Math.min(100, Math.max(0, primary.percent));
  const tone = quotaTone(primary.meter.status, primary.pool.state, percent);
  const label = quotaWindowLabel(primary.meter) || t('quota.title');
  const tooltip = (
    <div className="composer-quota-tip">
      {meters.map(({ pool, meter, percent: value }) => {
        const reset = formatResetAt(meter.resetsAt ?? undefined);
        return (
          <div key={`${pool.poolId}-${meter.meterId}`} className="composer-quota-tip-row">
            <span>
              {pool.label ? `${pool.label} · ` : ''}
              {quotaMeterLabel(meter)}
            </span>
            <strong>{formatPercent(value)}</strong>
            {reset ? <em>{reset}</em> : null}
          </div>
        );
      })}
    </div>
  );

  return (
    <Tooltip label={tooltip} withArrow={false} offset={8} multiline>
      <div
        className={cn('composer-quota', tone)}
        data-testid="composer-quota"
        data-profile-id={profileId}
        role="status"
        aria-label={t('quota.used', { label, percent: Math.round(percent) })}
      >
        <span className="composer-quota-label">{label}</span>
        <span className="composer-quota-track" aria-hidden="true">
          <i style={{ width: `${percent}%` }} />
        </span>
        <span className="composer-quota-value">{formatPercent(percent)}</span>
      </div>
    </Tooltip>
  );
}
