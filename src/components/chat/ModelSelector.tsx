import { useI18n, profileDescription, previewDescription } from '../../lib/i18n';
import { useState } from 'react';
import { Menu } from '@mantine/core';
import {
  IconCheck,
  IconChevronDown,
  IconChevronRight,
  IconLoader2,
  IconSparkles,
} from '@tabler/icons-react';
import type { AgentProfile, ProfileQuota, SessionMeta } from '../../types';
import { accent } from '../../lib/accents';
import {
  getModelChoices,
  getModelName,
  getWeightChoices,
  getWeightName,
  isProfileCatalogStale,
  weightOptionLabel,
} from '../../lib/sessionMeta';
import { cn } from '../../lib/format';
import {
  flattenQuotaMeters,
  formatQuotaReset,
  formatRemainingPercent,
  meterPercent,
  meterRemainingPercent,
  quotaMeterLabel,
  quotaMeterTone,
  quotaWindowLabel,
} from '../../lib/usage';
import { useTicker } from '../../lib/useTicker';

function shortenModelLabel(agentName: string, modelName: string | null): string | null {
  if (!modelName) return null;
  const agent = agentName.trim();
  if (!agent) return modelName;
  const lowerModel = modelName.toLowerCase();
  const candidates = [agent, agent.split(/\s+/)[0] ?? agent];
  for (const candidate of candidates) {
    if (!candidate) continue;
    if (lowerModel === candidate.toLowerCase()) return modelName;
    if (lowerModel.startsWith(candidate.toLowerCase())) {
      const rest = modelName.slice(candidate.length).replace(/^[\s·:：\-]+/, '').trim();
      if (rest) return rest;
    }
  }
  return modelName;
}

export interface ModelSelectorProps {
  profiles: AgentProfile[];
  profileId: string;
  profileQuotas?: Record<string, ProfileQuota>;
  /** Effective session meta for the selected profile (draft > persisted > cached). */
  meta?: SessionMeta | null;
  modelId?: string | null;
  weightId?: string | null;
  preparing?: Record<string, boolean>;
  disabled?: boolean;
  onSelect: (profileId: string, modelId?: string) => void;
  onSelectWeight: (profileId: string, weightId: string) => void;
  onPrepare?: (profileId: string) => void;
}

export function ModelSelector({
  profiles,
  profileId,
  profileQuotas,
  meta,
  modelId,
  weightId,
  preparing,
  disabled = false,
  onSelect,
  onSelectWeight,
  onPrepare,
}: ModelSelectorProps) {
  const { t } = useI18n();
  const [menuOpen, setMenuOpen] = useState(false);
  const hasQuota = profiles.some((profile) => {
    const quota = profileQuotas?.[profile.id];
    return (
      !!quota &&
      flattenQuotaMeters(quota.pools).some(({ meter }) => meterRemainingPercent(meter) !== null)
    );
  });
  const now = useTicker(menuOpen && hasQuota, 30_000);
  const selected = profiles.find((p) => p.id === profileId) ?? profiles[0];
  if (!selected) {
    return (
      <span className="model-selector-empty" title={t('picker.addFirst')}>
        {t('picker.empty')}
      </span>
    );
  }

  const selectedChoices = getModelChoices(meta);
  const currentId = modelId ?? selectedChoices.current;
  const currentName = getModelName(meta, currentId);
  const selectedWeights = getWeightChoices(meta);
  const currentWeightId = weightId ?? selectedWeights?.current ?? null;
  const currentWeightName = getWeightName(meta, currentWeightId);
  const selectedPreparing = !!preparing?.[selected.id];
  const shortModelName = shortenModelLabel(selected.name, currentName);
  const labelParts = [selected.name];
  if (shortModelName) labelParts.push(shortModelName);
  if (currentWeightName) labelParts.push(currentWeightName);
  const label = shortModelName || currentWeightName
    ? labelParts.join(' · ')
    : selectedPreparing
      ? t('picker.loading', { name: selected.name })
      : selected.name;

  return (
    <Menu
      position="top-end"
      offset={8}
      withinPortal
      opened={menuOpen}
      onChange={setMenuOpen}
      transitionProps={{ transition: 'pop', duration: 120 }}
      disabled={disabled}
    >
      <Menu.Target>
        <button
          type="button"
          className="model-selector-btn"
          disabled={disabled}
          data-testid="model-selector"
          data-profile-id={selected.id}
          data-model-id={currentId ?? undefined}
          data-weight-id={currentWeightId ?? undefined}
          title={`${selected.name}${currentName ? ` · ${currentName}` : ''}${currentWeightName ? ` · ${currentWeightName}` : ''}`}
        >
          {selectedPreparing && !currentName ? (
            <IconLoader2 size={14} className="spin model-selector-spinner" />
          ) : (
            <span className="model-selector-dot" style={{ background: accent(selected.accent).solid }} />
          )}
          <span className="model-selector-label truncate">{label}</span>
          <IconChevronDown size={13} className="model-selector-chevron" />
        </button>
      </Menu.Target>

      <Menu.Dropdown className="model-selector-menu" style={{ minWidth: 300 }}>
        <Menu.Label className="session-menu-label">{t('picker.choose')}</Menu.Label>
        {profiles.map((profile) => {
          const isSelected = profile.id === selected.id;
          const scopedMeta = isSelected ? meta : profile.cachedMeta;
          const choices = getModelChoices(scopedMeta);
          const weights = getWeightChoices(scopedMeta);
          const isPreparing = !!preparing?.[profile.id];
          const tone = accent(profile.accent);
          const showFallback = !isPreparing && choices.options.length === 0;
          const checkedModelId = isSelected ? currentId : choices.current;
          const checkedWeightId = isSelected ? currentWeightId : weights?.current ?? null;
          const quotaMeters = profileQuotas?.[profile.id]
            ? flattenQuotaMeters(profileQuotas[profile.id].pools)
                .map(({ pool, meter }) => {
                  const used = meterPercent(meter);
                  return { pool, meter, used, remaining: meterRemainingPercent(meter, used) };
                })
                .filter((entry): entry is typeof entry & { used: number; remaining: number } =>
                  entry.used !== null && entry.remaining !== null,
                )
                .slice(0, 2)
            : [];
          return (
            <Menu.Sub key={profile.id} openDelay={70} closeDelay={140}>
              <Menu.Sub.Target>
                <Menu.Sub.Item
                  onMouseEnter={() => {
                    if (isProfileCatalogStale(profile)) onPrepare?.(profile.id);
                  }}
                  leftSection={
                    <span className="model-menu-tile" style={{ background: tone.bg, color: tone.fg }}>
                      <IconSparkles size={14} />
                    </span>
                  }
                  rightSection={
                    isPreparing ? (
                      <IconLoader2 size={14} className="spin model-menu-spinner" />
                    ) : (
                      <IconChevronRight size={14} className="model-menu-arrow" />
                    )
                  }
                  data-testid={`model-agent-${profile.id}`}
                >
                  <span className="model-menu-item">
                    <span className="model-menu-name">{profile.name}</span>
                    <span className="model-menu-desc">{profileDescription(profile.description) || t('picker.agents')}</span>
                  </span>
                </Menu.Sub.Item>
              </Menu.Sub.Target>
              <Menu.Sub.Dropdown className="model-submenu" style={{ minWidth: 290, maxHeight: 400, overflowY: 'auto' }}>
                {quotaMeters.length > 0 ? (
                  <>
                    <Menu.Label className="session-menu-label">{profile.name} {t('picker.quota')}</Menu.Label>
                    <div className="model-quota-strip" data-testid="model-quota-strip">
                      {quotaMeters.map(({ pool, meter, remaining }) => {
                        const tone = quotaMeterTone(meter, pool.state, remaining, now);
                        const reset = formatQuotaReset(meter.resetsAt ?? undefined, now);
                        const remainingText = t('quota.remaining', {
                          amount: formatRemainingPercent(remaining),
                          unit: '',
                        });
                        const attribution = [pool.label, quotaMeterLabel(meter)]
                          .filter(Boolean)
                          .join(' · ');
                        return (
                          <span
                            key={`${pool.poolId}-${meter.meterId}`}
                            className={cn('model-quota-item', tone)}
                            title={`${attribution} · ${remainingText}${reset.full ? ` · ${reset.full}` : ''}`}
                          >
                            {quotaWindowLabel(meter)} {remainingText}
                          </span>
                        );
                      })}
                    </div>
                    <Menu.Divider />
                  </>
                ) : null}
                {weights && weights.options.length > 0 ? (
                  <>
                    <Menu.Label className="session-menu-label">{profile.name} {t('picker.effort')}</Menu.Label>
                    <div className="model-weight-grid" role="group" aria-label={t('picker.effortFor', { name: profile.name })}>
                      {weights.options.map((choice) => {
                        const current = isSelected && checkedWeightId === choice.id;
                        return (
                          <Menu.Item
                            key={choice.id}
                            onClick={() => onSelectWeight(profile.id, choice.id)}
                            className={cn('model-weight-chip', current && 'is-current')}
                            title={choice.description ?? undefined}
                            data-testid="weight-option"
                            data-weight-id={choice.id}
                          >
                            {choice.name || weightOptionLabel(choice)}
                          </Menu.Item>
                        );
                      })}
                    </div>
                    <Menu.Divider />
                  </>
                ) : null}
                <Menu.Label className="session-menu-label">{profile.name} {t('picker.model')}</Menu.Label>
                {isPreparing && choices.options.length === 0 ? (
                  <Menu.Item disabled leftSection={<IconLoader2 size={14} className="spin" />}>
                    {t('picker.reading')}
                  </Menu.Item>
                ) : null}
                {showFallback ? (
                  <Menu.Item
                    onClick={() => onSelect(profile.id)}
                    rightSection={isSelected ? <IconCheck size={14} className="session-menu-check" /> : null}
                  >
                    <span className="model-menu-item">
                      <span className="model-menu-name">{t('picker.use', { name: profile.name })}</span>
                      <span className="model-menu-desc">{t('picker.fallback')}</span>
                    </span>
                  </Menu.Item>
                ) : null}
                {choices.options.map((choice) => (
                  <Menu.Item
                    key={choice.id}
                    onClick={() => onSelect(profile.id, choice.id)}
                    rightSection={
                      isSelected && checkedModelId === choice.id ? (
                        <IconCheck size={14} className="session-menu-check" />
                      ) : null
                    }
                    data-testid="model-option"
                    data-model-id={choice.id}
                  >
                    <span className="model-menu-item">
                      <span className={cn('model-menu-name', isSelected && checkedModelId === choice.id && 'is-current')}>
                        {choice.name}
                      </span>
                      {choice.description ? <span className="model-menu-desc">{previewDescription(choice.description)}</span> : null}
                    </span>
                  </Menu.Item>
                ))}
              </Menu.Sub.Dropdown>
            </Menu.Sub>
          );
        })}
      </Menu.Dropdown>
    </Menu>
  );
}
