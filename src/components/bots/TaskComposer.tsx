import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { IconArrowUp, IconLoader2 } from '@tabler/icons-react';
import type { AgentProfile, Bot, ProfileQuota } from '../../types';
import type { ConfigOverrides } from '../../lib/bridgeTypes';
import { continueMarkdown } from '../../lib/markdownInput';
import { useModelPicker } from '../../lib/useModelPicker';
import { useQuotaRefresh } from '../../lib/useQuotaRefresh';
import { ModelSelector } from '../chat/ModelSelector';
import { QuotaIndicator } from '../chat/QuotaIndicator';

interface TaskComposerProps {
  bot: Bot;
  profiles: AgentProfile[];
  profileQuotas?: Record<string, ProfileQuota>;
  onSubmit: (prompt: string, modelId: string, configOverrides?: ConfigOverrides) => Promise<boolean>;
}

export function TaskComposer({ bot, profiles, profileQuotas, onSubmit }: TaskComposerProps) {
  const [prompt, setPrompt] = useState('');
  const [profileId, setProfileId] = useState(bot.modelId);
  const [pendingModelId, setPendingModelId] = useState<string | null>(null);
  const [pendingWeightId, setPendingWeightId] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const pendingSelectionRef = useRef<{ start: number; end: number } | null>(null);

  useLayoutEffect(() => {
    const el = textareaRef.current;
    const pending = pendingSelectionRef.current;
    if (!el || !pending) return;
    pendingSelectionRef.current = null;
    el.focus();
    el.setSelectionRange(pending.start, pending.end);
  }, [prompt]);

  useEffect(() => {
    setProfileId(profiles.some((p) => p.id === bot.modelId) ? bot.modelId : profiles[0]?.id ?? '');
    setPendingModelId(null);
    setPendingWeightId(null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [bot.id, bot.modelId]);

  const picker = useModelPicker({
    profiles,
    profileId,
    setProfileId,
    pendingModelId,
    setPendingModelId,
    pendingWeightId,
    setPendingWeightId,
    persistedMeta: null,
    persistedProfileId: profileId,
  });
  useQuotaRefresh(profileId, profileQuotas);

  useEffect(() => {
    const el = textareaRef.current;
    if (!el) return;
    el.style.height = 'auto';
    el.style.height = `${Math.min(el.scrollHeight, 210)}px`;
  }, [prompt]);

  const canSend = prompt.trim().length > 0 && !!profileId && !sending;

  const submit = async () => {
    if (!canSend) return;
    setSending(true);
    try {
      const overrides = picker.configOverrides;
      const ok = await onSubmit(prompt.trim(), profileId, overrides);
      if (ok) {
        setPrompt('');
        textareaRef.current?.focus();
      }
    } finally {
      setSending(false);
    }
  };

  return (
    <div className="task-composer" data-testid="task-composer">
      <textarea
        ref={textareaRef}
        className="task-composer-input"
        value={prompt}
        onChange={(e) => setPrompt(e.target.value)}
        onKeyDown={(e) => {
          if (e.key !== 'Enter' || e.nativeEvent.isComposing) return;
          if (e.metaKey || e.ctrlKey) {
            e.preventDefault();
            void submit();
            return;
          }
          const el = e.currentTarget;
          const next = continueMarkdown(prompt, el.selectionStart ?? prompt.length, el.selectionEnd ?? prompt.length);
          if (!next) return;
          e.preventDefault();
          pendingSelectionRef.current = { start: next.selectionStart, end: next.selectionEnd };
          setPrompt(next.value);
        }}
        placeholder={`描述一个任务，${bot.name} 会按规范执行并交付结果…`}
        rows={1}
        aria-label="描述任务"
        data-testid="task-input"
      />
      <div className="task-composer-bar">
        <div className="task-composer-send">
          <QuotaIndicator profileId={profileId} profileQuotas={profileQuotas} />
          <ModelSelector
            profiles={profiles}
            profileId={profileId}
            profileQuotas={profileQuotas}
            meta={picker.meta}
            modelId={picker.currentModelId}
            weightId={picker.currentWeightId}
            preparing={picker.preparing}
            disabled={sending}
            onSelect={picker.selectModel}
            onSelectWeight={picker.selectWeight}
            onPrepare={(id) => void picker.prepareProfile(id)}
          />
          <button
            type="button"
            className="btn btn-ink"
            disabled={!canSend}
            onClick={() => void submit()}
            data-testid="task-dispatch"
          >
            {sending ? <IconLoader2 size={15} className="spin" /> : <IconArrowUp size={16} stroke={2.2} />}
            派发任务
          </button>
        </div>
      </div>
    </div>
  );
}
