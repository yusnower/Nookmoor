import { useI18n } from '../../lib/i18n';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { IconArrowDown } from '@tabler/icons-react';
import type { AccentKey, AcpTarget, Bot, ChatMessage } from '../../types';
import type { StreamDraft } from '../../lib/streamStore';
import { cn } from '../../lib/format';
import { PersistedAssistantMessage, StreamingMessage, UserMessage } from './Message';

export interface ChatThreadProps {
  messages: ChatMessage[];
  draft?: StreamDraft | null;
  bot?: Bot | null;
  agentAccent?: AccentKey | null;
  target: AcpTarget;
  basePath?: string | null;
  onAnswerPermission: (target: AcpTarget, requestId: string, optionId: string | null) => Promise<void>;
  emptyState?: ReactNode;
  className?: string;
}

export function ChatThread({
  messages,
  draft,
  bot,
  agentAccent,
  target,
  basePath,
  onAnswerPermission,
  emptyState,
  className,
}: ChatThreadProps) {
  const { t } = useI18n();
  const scrollRef = useRef<HTMLDivElement>(null);
  const atBottomRef = useRef(true);
  const prevCountRef = useRef(messages.length);
  const prevPermRef = useRef<string | null>(null);
  const [atBottom, setAtBottom] = useState(true);

  const scrollToBottom = (behavior: ScrollBehavior = 'auto') => {
    const el = scrollRef.current;
    if (!el) return;
    el.scrollTo({ top: el.scrollHeight, behavior });
    atBottomRef.current = true;
    setAtBottom(true);
  };

  useEffect(() => {
    scrollToBottom('auto');
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const draftTextLength = draft?.assistantText.length ?? 0;
  const draftStepCount = draft?.steps.length ?? 0;
  const draftReasoningLength = draft?.reasoning.length ?? 0;
  const draftPermId = draft?.permission?.requestId ?? null;
  const draftRunning = draft?.running ?? false;

  useEffect(() => {
    const gotNewMessage = messages.length > prevCountRef.current;
    const gotPermission = !!draftPermId && draftPermId !== prevPermRef.current;
    prevCountRef.current = messages.length;
    prevPermRef.current = draftPermId;
    if (gotNewMessage || gotPermission || atBottomRef.current) {
      const el = scrollRef.current;
      if (el) el.scrollTop = el.scrollHeight;
    }
  }, [messages.length, draftTextLength, draftStepCount, draftReasoningLength, draftPermId, draftRunning]);

  const handleScroll = () => {
    const el = scrollRef.current;
    if (!el) return;
    const distance = el.scrollHeight - el.scrollTop - el.clientHeight;
    const near = distance < 96;
    atBottomRef.current = near;
    setAtBottom((prev) => (prev === near ? prev : near));
  };

  const isEmpty = messages.length === 0 && !draft;

  return (
    <div className={cn('chat-scroll-wrap', className)}>
      <div className="chat-scroll" ref={scrollRef} onScroll={handleScroll} data-testid="chat-scroll">
        {isEmpty ? (
          emptyState
        ) : (
          <div className="chat-thread">
            {messages.map((message) =>
              message.role === 'user' ? (
                <UserMessage key={message.id} message={message} />
              ) : (
                <div key={message.id} className="fade-up">
                  <PersistedAssistantMessage
                    message={message}
                    bot={bot}
                    agentAccent={agentAccent}
                    basePath={basePath}
                  />
                </div>
              ),
            )}
            {draft ? (
              <StreamingMessage
                draft={draft}
                bot={bot}
                agentAccent={agentAccent}
                basePath={basePath}
                onAnswerPermission={(requestId, optionId) =>
                  onAnswerPermission(target, requestId, optionId)
                }
              />
            ) : null}
          </div>
        )}
      </div>
      {!isEmpty && !atBottom ? (
        <button
          type="button"
          className="chat-jump-btn fade-in"
          onClick={() => scrollToBottom('smooth')}
          aria-label={t('chat.toBottom')}
        >
          <IconArrowDown size={16} />
        </button>
      ) : null}
    </div>
  );
}
