import { Store } from '@tanstack/react-store';
import type {
  AcpEvent,
  AcpTarget,
  ChildAgent,
  PermissionDecision,
  PermissionRequestInfo,
  PlanEntry,
  SessionMeta,
  ToolStep,
} from '../types';

export interface StreamDraft {
  key: string;
  target: AcpTarget;
  running: boolean;
  cancelling: boolean;
  /** Local identity preserved from prime through the first turn_started of the same turn. */
  turnToken: string;
  messageId?: string;
  startedAt: number;
  assistantText: string;
  reasoning: string;
  steps: ToolStep[];
  plan: PlanEntry[];
  subagents: ChildAgent[];
  permission: PermissionRequestInfo | null;
  decisions: PermissionDecision[];
  meta: SessionMeta | null;
  agentName?: string | null;
  error?: string | null;
  lastActivityAt: number;
  touched: boolean;
}

export interface StreamState {
  drafts: Record<string, StreamDraft>;
}

export const streamStore = new Store<StreamState>({ drafts: {} });

let turnTokenSeq = 0;

function newTurnToken(): string {
  turnTokenSeq += 1;
  return `turn-${Date.now().toString(36)}-${turnTokenSeq}`;
}

export function streamKey(target: AcpTarget): string {
  return `${target.kind}:${target.id}`;
}

export function mergeStep(steps: ToolStep[], incoming: ToolStep): ToolStep[] {
  const index = steps.findIndex((s) => s.toolCallId === incoming.toolCallId);
  if (index === -1) return [...steps, incoming];
  const existing = steps[index];
  const merged: ToolStep = {
    ...existing,
    ...incoming,
    // Partial tool_call_update payloads carry null for omitted fields — never erase known values.
    title: incoming.title || existing.title,
    kind: incoming.kind ?? existing.kind,
    status: incoming.status ?? existing.status,
    locations: incoming.locations ?? existing.locations,
    rawInput: incoming.rawInput !== undefined && incoming.rawInput !== null ? incoming.rawInput : existing.rawInput,
    rawOutput:
      incoming.rawOutput !== undefined && incoming.rawOutput !== null ? incoming.rawOutput : existing.rawOutput,
    content: incoming.content ?? existing.content,
  };
  const next = [...steps];
  next[index] = merged;
  return next;
}

export function mergeMeta(base: SessionMeta | null | undefined, patch: SessionMeta): SessionMeta {
  return {
    ...(base ?? {}),
    ...patch,
    configOptions: patch.configOptions !== undefined ? patch.configOptions : base?.configOptions,
    models: patch.models !== undefined ? patch.models : base?.models,
    modes: patch.modes !== undefined ? patch.modes : base?.modes,
    configValues: patch.configValues !== undefined ? patch.configValues : base?.configValues,
  };
}

export function applyStreamEvent(event: AcpEvent): void {
  const key = streamKey(event.target);
  streamStore.setState((state) => {
    const existing = state.drafts[key];
    const now = Date.now();

    switch (event.type) {
      case 'turn_started': {
        // A locally primed/queued draft and the first turn_started belong to the same turn.
        const primed = existing?.running && !existing.messageId;
        const draft: StreamDraft = {
          key,
          target: event.target,
          running: true,
          cancelling: primed ? existing.cancelling : false,
          turnToken: primed ? existing.turnToken : newTurnToken(),
          messageId: event.messageId,
          startedAt: new Date(event.startedAt).getTime() || now,
          assistantText: '',
          reasoning: '',
          steps: [],
          plan: [],
          subagents: [],
          permission: null,
          decisions: [],
          meta: existing?.meta ?? null,
          agentName: event.agentName ?? existing?.agentName ?? null,
          error: null,
          lastActivityAt: now,
          touched: false,
        };
        return { drafts: { ...state.drafts, [key]: draft } };
      }

      case 'session_ready':
      case 'config_update': {
        // No active draft means this update belongs to an idle session; persisted meta is refreshed via query invalidation.
        if (!existing) return state;
        const draft: StreamDraft = {
          ...existing,
          meta: mergeMeta(existing.meta, event.meta),
          agentName: event.meta.agentName ?? existing.agentName,
          lastActivityAt: now,
          touched: true,
        };
        return { drafts: { ...state.drafts, [key]: draft } };
      }

      case 'message_delta': {
        const base = existing ?? emptyDraft(key, event.target);
        const draft: StreamDraft = {
          ...base,
          assistantText: base.assistantText + event.text,
          lastActivityAt: now,
          touched: true,
        };
        return { drafts: { ...state.drafts, [key]: draft } };
      }

      case 'thought_delta': {
        const base = existing ?? emptyDraft(key, event.target);
        const draft: StreamDraft = {
          ...base,
          reasoning: base.reasoning + event.text,
          lastActivityAt: now,
          touched: true,
        };
        return { drafts: { ...state.drafts, [key]: draft } };
      }

      case 'tool_call': {
        const base = existing ?? emptyDraft(key, event.target);
        const draft: StreamDraft = {
          ...base,
          steps: mergeStep(base.steps, event.toolCall),
          lastActivityAt: now,
          touched: true,
        };
        return { drafts: { ...state.drafts, [key]: draft } };
      }

      case 'plan': {
        const base = existing ?? emptyDraft(key, event.target);
        return {
          drafts: {
            ...state.drafts,
            [key]: { ...base, plan: event.entries, lastActivityAt: now, touched: true },
          },
        };
      }

      case 'subagents': {
        const base = existing ?? emptyDraft(key, event.target);
        return {
          drafts: {
            ...state.drafts,
            [key]: { ...base, subagents: event.subagents, lastActivityAt: now },
          },
        };
      }

      case 'permission_request': {
        const base = existing ?? emptyDraft(key, event.target);
        return {
          drafts: {
            ...state.drafts,
            [key]: { ...base, permission: event.request, lastActivityAt: now, touched: true },
          },
        };
      }

      case 'permission_resolved': {
        const base = existing ?? emptyDraft(key, event.target);
        const decision: PermissionDecision = {
          requestId: event.requestId,
          optionId: event.optionId ?? null,
          optionName: event.optionName ?? null,
          cancelled: !!event.cancelled,
          decidedAt: new Date().toISOString(),
        };
        const decisions = [...base.decisions.filter((d) => d.requestId !== event.requestId), decision];
        return {
          drafts: {
            ...state.drafts,
            [key]: {
              ...base,
              permission: base.permission?.requestId === event.requestId ? null : base.permission,
              decisions,
              lastActivityAt: now,
              touched: true,
            },
          },
        };
      }

      case 'turn_finished': {
        const base = existing ?? emptyDraft(key, event.target);
        return {
          drafts: {
            ...state.drafts,
            [key]: {
              ...base,
              // Keep `running` true until the persisted snapshot has been refetched.
              error: event.error ?? null,
              cancelling: false,
              lastActivityAt: now,
            },
          },
        };
      }

      default:
        return state;
    }
  });
}

function emptyDraft(key: string, target: AcpTarget): StreamDraft {
  return {
    key,
    target,
    running: true,
    cancelling: false,
    turnToken: newTurnToken(),
    startedAt: Date.now(),
    assistantText: '',
    reasoning: '',
    steps: [],
    plan: [],
    subagents: [],
    permission: null,
    decisions: [],
    meta: null,
    agentName: null,
    error: null,
    lastActivityAt: Date.now(),
    touched: false,
  };
}

/** Mark a draft as running locally before the backend's first event lands. */
export function primeDraft(target: AcpTarget, messageId?: string, agentName?: string | null): void {
  const key = streamKey(target);
  streamStore.setState((state) => ({
    drafts: {
      ...state.drafts,
      [key]: {
        ...emptyDraft(key, target),
        messageId,
        agentName: agentName ?? null,
      },
    },
  }));
}

/** Prime only when no live draft (e.g. an early turn_started) already exists for the target. */
export function primeDraftIfIdle(
  target: AcpTarget,
  messageId?: string,
  agentName?: string | null,
): void {
  if (streamStore.state.drafts[streamKey(target)]) return;
  primeDraft(target, messageId, agentName);
}

export function markDraftCancelling(target: AcpTarget): void {
  const key = streamKey(target);
  streamStore.setState((state) => {
    const draft = state.drafts[key];
    if (!draft) return state;
    return { drafts: { ...state.drafts, [key]: { ...draft, cancelling: true } } };
  });
}

export function clearDraftCancelling(target: AcpTarget, turnToken?: string): void {
  const key = streamKey(target);
  streamStore.setState((state) => {
    const draft = state.drafts[key];
    if (!draft || !draft.cancelling) return state;
    if (turnToken && draft.turnToken !== turnToken) return state;
    return { drafts: { ...state.drafts, [key]: { ...draft, cancelling: false } } };
  });
}

export function setDraftPermission(target: AcpTarget, permission: PermissionRequestInfo | null): void {
  const key = streamKey(target);
  streamStore.setState((state) => {
    const draft = state.drafts[key];
    if (!draft) return state;
    return { drafts: { ...state.drafts, [key]: { ...draft, permission } } };
  });
}

export function clearDraft(target: AcpTarget, messageId?: string | null): void {
  const key = streamKey(target);
  streamStore.setState((state) => {
    const draft = state.drafts[key];
    if (!draft) return state;
    // A queued follow-up turn may already have started or been primed before the previous
    // turn's snapshot refresh finishes; never clear that newer draft.
    if (messageId && draft.messageId !== messageId) return state;
    const drafts = { ...state.drafts };
    delete drafts[key];
    return { drafts };
  });
}

export function clearAllDrafts(): void {
  streamStore.setState(() => ({ drafts: {} }));
}
