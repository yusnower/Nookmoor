export type AccentKey = 'lime' | 'coral' | 'sky' | 'violet' | 'amber' | 'rose' | 'teal' | 'ink';

export type TargetKind = 'conversation' | 'bot_chat' | 'task';

export interface AcpTarget {
  kind: TargetKind;
  id: string;
}

export type AttachmentKind = 'image' | 'text' | 'file';

export interface Attachment {
  id: string;
  name: string;
  path?: string;
  mime: string;
  size: number;
  kind: AttachmentKind;
  /** Inline preview / content for browser fallback and image previews. */
  dataUrl?: string;
  /** UTF-8 contents for small text files in browser fallback. */
  text?: string;
}

export interface AgentInfo {
  name: string;
  version?: string | null;
  title?: string | null;
}

export interface ConfigSelectOption {
  value: string;
  name: string;
  description?: string | null;
}

export interface ConfigSelectGroup {
  group: string;
  name: string;
  options: ConfigSelectOption[];
}

export interface ConfigOption {
  id: string;
  name: string;
  description?: string | null;
  category?: string | null;
  type: 'select' | 'boolean';
  currentValue: string | boolean;
  options?: Array<ConfigSelectOption | ConfigSelectGroup>;
}

export interface SessionModelInfo {
  modelId: string;
  name: string;
  description?: string | null;
}

export interface SessionModels {
  currentModelId: string;
  availableModels: SessionModelInfo[];
}

export interface SessionMode {
  id: string;
  name: string;
  description?: string | null;
}

export interface SessionModes {
  currentModeId: string;
  availableModes: SessionMode[];
}

export interface SessionMeta {
  configOptions?: ConfigOption[] | null;
  models?: SessionModels | null;
  modes?: SessionModes | null;
  configValues?: Record<string, string | boolean> | null;
  agentName?: string | null;
  agentVersion?: string | null;
  agentCapabilities?: Record<string, unknown> | null;
  /** Which AgentProfile produced this meta; used to reset stale config when switching agents. */
  profileId?: string | null;
}

export type ToolStatus = 'pending' | 'in_progress' | 'completed' | 'failed';

export interface ToolLocation {
  path: string;
  line?: number | null;
}

export interface ToolStep {
  toolCallId: string;
  title: string;
  kind?: string | null;
  status: ToolStatus;
  locations?: ToolLocation[] | null;
  rawInput?: unknown;
  rawOutput?: unknown;
  content?: unknown[] | null;
}

export type PlanStatus = 'pending' | 'in_progress' | 'completed';

export interface PlanEntry {
  content: string;
  priority?: string | null;
  status: PlanStatus;
}

export interface PermissionOption {
  optionId: string;
  name: string;
  kind: string;
}

export interface ToolCallPreview {
  toolCallId?: string | null;
  title?: string | null;
  kind?: string | null;
  status?: ToolStatus | null;
  locations?: ToolLocation[] | null;
  rawInput?: unknown;
  rawOutput?: unknown;
}

export interface PermissionRequestInfo {
  requestId: string;
  toolCall: ToolCallPreview;
  options: PermissionOption[];
  createdAt: string;
}

export interface PermissionDecision {
  requestId: string;
  optionId?: string | null;
  optionName?: string | null;
  cancelled?: boolean;
  decidedAt: string;
}

export interface PermissionRecord extends PermissionRequestInfo {
  decision?: PermissionDecision | null;
}

export interface UsageInfo {
  inputTokens?: number | null;
  outputTokens?: number | null;
  totalTokens?: number | null;
  thoughtTokens?: number | null;
  cachedReadTokens?: number | null;
  cachedWriteTokens?: number | null;
}

export interface AgentProfile {
  id: string;
  name: string;
  description: string;
  command: string;
  args: string[];
  env: Array<{ key: string; value: string }>;
  proxy?: string;
  accent: AccentKey;
  enabled: boolean;
  /** Maximum parallel ACP turns for this agent across all tasks/chats (default 5). */
  maxConcurrent?: number;
  /** Last discovered session options/models for this agent, used by the model picker before a session exists. */
  cachedMeta?: SessionMeta | null;
  /** ISO timestamp of the last successful model/weight catalog refresh. */
  cachedMetaUpdatedAt?: string | null;
  /** Legacy flag from older preview data; removed by migration and never shown in the UI. */
  isDemo?: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface Bot {
  id: string;
  name: string;
  role: string;
  avatar: string;
  accent: AccentKey;
  /** The local project directory that acts as this bot's long-term memory. */
  projectPath: string;
  /** Optional house rules sent with every conversation and task. */
  protocol: string;
  /** Default ACP model profile. */
  modelId: string;
  createdAt: string;
  updatedAt: string;
}

export type ChildAgentStatus = 'running' | 'done' | 'error' | 'cancelled';

/** A child ACP/subagent session spawned by the active agent while a turn runs. */
export interface ChildAgent {
  id: string;
  name?: string | null;
  task?: string | null;
  status: ChildAgentStatus;
  progress?: string | null;
  message?: string | null;
  logs?: string[];
  startedAt?: string | null;
  updatedAt?: string | null;
}

export interface ChatMessage {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  createdAt: string;
  attachments?: Attachment[];
  reasoning?: string;
  steps?: ToolStep[];
  plan?: PlanEntry[];
  permissionHistory?: PermissionRecord[];
  subagents?: ChildAgent[];
  status?: 'done' | 'error' | 'cancelled';
  error?: string;
  stopReason?: string;
  durationMs?: number;
  usage?: UsageInfo | null;
  agentName?: string;
  agentId?: string;
  modelName?: string;
}

export interface Conversation {
  id: string;
  title: string;
  modelId: string;
  cwd?: string | null;
  messages: ChatMessage[];
  meta?: SessionMeta | null;
  createdAt: string;
  updatedAt: string;
}

export interface BotChatThread {
  messages: ChatMessage[];
  meta?: SessionMeta | null;
  updatedAt: string;
}

export type TaskStatus = 'queued' | 'running' | 'waiting_approval' | 'review' | 'done' | 'error' | 'cancelled';

export interface Task {
  id: string;
  botId: string;
  title: string;
  prompt: string;
  /** Full conversation history of this task. A card is just a conversation shown as a card. */
  messages: ChatMessage[];
  modelId: string;
  status: TaskStatus;
  createdAt: string;
  updatedAt: string;
  startedAt?: string | null;
  finishedAt?: string | null;
  result?: string;
  error?: string | null;
  stopReason?: string | null;
  durationMs?: number | null;
  usage?: UsageInfo | null;
  steps: ToolStep[];
  plan: PlanEntry[];
  /** Child ACP sessions spawned during the latest run; cleared when a new turn starts. */
  subagents?: ChildAgent[];
  pendingPermission?: PermissionRequestInfo | null;
  permissionHistory: PermissionRecord[];
  attachments?: Attachment[];
  meta?: SessionMeta | null;
  sessionId?: string | null;
  agentName?: string | null;
}

export interface Settings {
  defaultModelId?: string | null;
  notifications: boolean;
  autoOpenTaskDetail: boolean;
  /** Revision of one-time additions to the default agent profile list. */
  profilesRevision: number;
}

export interface QuotaMeter {
  meterId: string;
  label?: string | null;
  usedPercent?: number | null;
  used?: number | null;
  limit?: number | null;
  remaining?: number | null;
  unit?: string | null;
  /** ISO 8601 duration reported by ACP, e.g. PT5H / P7D / P1M. */
  window?: string | null;
  resetsAt?: string | null;
  status?: 'ok' | 'warning' | 'exceeded' | string | null;
}

export interface QuotaPool {
  poolId: string;
  label?: string | null;
  description?: string | null;
  url?: string | null;
  state?: 'available' | 'exhausted' | 'unavailable' | string | null;
  meters: QuotaMeter[];
}

export interface ProfileQuota {
  pools: QuotaPool[];
  updatedAt: string;
}

export interface AppMeta {
  dataDir: string;
  runtime: string;
  version: string;
  desktop: boolean;
}

export interface AppData {
  schemaVersion: number;
  bots: Bot[];
  tasks: Task[];
  conversations: Conversation[];
  botChats: Record<string, BotChatThread>;
  profiles: AgentProfile[];
  settings: Settings;
  profileQuotas: Record<string, ProfileQuota>;
  meta: AppMeta;
}

export interface ProjectInfo {
  path: string;
  name: string;
  exists: boolean;
  isDir: boolean;
  isGit: boolean;
  gitBranch?: string | null;
  hasAgentsMd: boolean;
  agentsMdExcerpt?: string | null;
  readmeExcerpt?: string | null;
  fileCount: number;
  topEntries: string[];
}

export interface AgentTestResult {
  ok: boolean;
  durationMs: number;
  agentInfo?: AgentInfo | null;
  protocolVersion?: number | null;
  capabilities?: Record<string, unknown> | null;
  authMethods?: unknown[] | null;
  error?: string | null;
  stderrTail?: string | null;
}

/* ----------------------------- ACP event stream ---------------------------- */

export type AcpEvent =
  | {
      target: AcpTarget;
      type: 'turn_started';
      messageId: string;
      startedAt: string;
      agentName?: string | null;
    }
  | {
      target: AcpTarget;
      type: 'session_ready';
      sessionId?: string | null;
      meta: SessionMeta;
    }
  | {
      target: AcpTarget;
      type: 'config_update';
      meta: SessionMeta;
    }
  | { target: AcpTarget; type: 'message_delta'; text: string }
  | { target: AcpTarget; type: 'thought_delta'; text: string }
  | { target: AcpTarget; type: 'tool_call'; toolCall: ToolStep }
  | { target: AcpTarget; type: 'plan'; entries: PlanEntry[] }
  | { target: AcpTarget; type: 'permission_request'; request: PermissionRequestInfo }
  | {
      target: AcpTarget;
      type: 'permission_resolved';
      requestId: string;
      optionId?: string | null;
      optionName?: string | null;
      cancelled?: boolean;
    }
  | {
      target: AcpTarget;
      type: 'turn_finished';
      messageId?: string | null;
      stopReason: string;
      durationMs: number;
      usage?: UsageInfo | null;
      error?: string | null;
      cancelled?: boolean;
    }
  | {
      target: AcpTarget;
      type: 'task_title_updated';
      title: string;
    }
  | {
      target: AcpTarget;
      type: 'subagents';
      subagents: ChildAgent[];
    };

export interface PromptInput {
  target: AcpTarget;
  profileId: string;
  cwd?: string | null;
  text: string;
  attachments: Attachment[];
  /** `chat` uses the caller's text verbatim; `bot` wraps it in the bot's protocol. */
  mode: 'chat' | 'task' | 'bot_chat';
  botId?: string;
  botName?: string;
  botRole?: string;
  protocol?: string;
  projectName?: string;
}
