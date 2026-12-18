import type {
  AgentProfile,
  AppData,
  Bot,
  ChatMessage,
  Conversation,
  PlanEntry,
  ProfileQuota,
  SessionMeta,
  Task,
  ToolStep,
} from '../../types';

function ago(ms: number): string {
  return new Date(Date.now() - ms).toISOString();
}

const MIN = 60_000;
const HOUR = 60 * MIN;
const DAY = 24 * HOUR;

export const DEMO_META: SessionMeta = {
  configOptions: [
    {
      id: 'model',
      name: '模型',
      description: '为本次会话选择模型（预览）',
      category: 'model',
      type: 'select',
      currentValue: 'demo-2.5',
      options: [
        { value: 'demo-2.5', name: 'OpenCode 标准', description: '均衡 · 适合大多数任务' },
        { value: 'demo-2.5-pro', name: 'OpenCode 增强', description: '深度推理 · 更完整的分析' },
        { value: 'demo-mini', name: 'OpenCode 轻量', description: '轻量快速 · 适合简单问答' },
      ],
    },
    {
      id: 'effort',
      name: 'Effort',
      category: 'thought_level',
      type: 'select',
      currentValue: 'default',
      options: [
        { value: 'none', name: 'None' },
        { value: 'low', name: 'Low' },
        { value: 'high', name: 'High' },
        { value: 'max', name: 'Max' },
        { value: 'default', name: 'Default' },
      ],
    },
    {
      id: 'mode',
      name: 'Working mode',
      category: 'mode',
      type: 'select',
      currentValue: 'balanced',
      options: [
        { value: 'balanced', name: 'Balanced' },
        { value: 'deep', name: 'Deep' },
        { value: 'fast', name: 'Fast' },
      ],
    },
  ],
  configValues: { model: 'demo-2.5', effort: 'default', mode: 'balanced' },
  agentName: 'OpenCode',
  agentVersion: 'preview',
  agentCapabilities: { loadSession: false, promptCapabilities: { image: true, embeddedContext: true } },
};

function variantMeta(
  agentName: string,
  models: Array<{ value: string; name: string; description?: string }>,
  weight?: {
    id: string;
    name: string;
    current: string;
    options: Array<{ value: string; name: string }>;
  },
): SessionMeta {
  const baseOptions = DEMO_META.configOptions ?? [];
  const modelOption = baseOptions.find((o) => o.id === 'model');
  if (!modelOption) return { ...DEMO_META, agentName };
  const weightOption = weight
    ? {
        id: weight.id,
        name: weight.name,
        description: '模型权重 / 推理强度',
        category: 'thought_level',
        type: 'select' as const,
        currentValue: weight.current,
        options: weight.options,
      }
    : baseOptions.find((o) => o.category === 'thought_level');
  const configOptions = [
    { ...modelOption, currentValue: models[0]?.value ?? modelOption.currentValue, options: models },
    ...(weightOption ? [weightOption] : []),
    ...baseOptions.filter((o) => o.category !== 'model' && o.category !== 'thought_level'),
  ];
  const configValues: Record<string, string> = {
    model: models[0]?.value ?? 'demo-2.5',
  };
  if (weightOption && typeof weightOption.currentValue === 'string') {
    configValues[weightOption.id] = weightOption.currentValue;
  }
  configValues.mode = 'balanced';
  return {
    ...DEMO_META,
    agentName,
    configOptions,
    configValues,
  };
}

const CODEX_META_BASE: SessionMeta = variantMeta(
  'Codex',
  [
    { value: 'gpt-5-codex', name: 'GPT-5 Codex', description: '默认 · 适合代码理解、修改与任务执行' },
    { value: 'gpt-5-codex-mini', name: 'GPT-5 Codex Mini', description: '更快 · 适合轻量修改与验证' },
    { value: 'gpt-5', name: 'GPT-5', description: '通用推理 · 适合分析与写作' },
  ],
  {
    id: 'reasoning_effort',
    name: 'Reasoning effort',
    current: 'medium',
    options: [
      { value: 'low', name: 'Low' },
      { value: 'medium', name: 'Medium' },
      { value: 'high', name: 'High' },
      { value: 'xhigh', name: 'Xhigh' },
      { value: 'max', name: 'Max' },
      { value: 'ultra', name: 'Ultra' },
      { value: 'persistent', name: 'Persistent' },
    ],
  },
);
export const CODEX_META: SessionMeta = withQuotaCapability(CODEX_META_BASE);

const CLAUDE_META_BASE: SessionMeta = variantMeta(
  'Claude Code',
  [
    { value: 'claude-sonnet-4-5', name: 'Claude Sonnet 4.5', description: '均衡 · 代码与工具调用' },
    { value: 'claude-opus-4-1', name: 'Claude Opus 4.1', description: '深度推理 · 复杂重构' },
    { value: 'claude-haiku-4-5', name: 'Claude Haiku 4.5', description: '轻量快速 · 简单问答' },
  ],
  {
    id: 'effort',
    name: 'Effort',
    current: 'medium',
    options: [
      { value: 'default', name: 'Default' },
      { value: 'low', name: 'Low' },
      { value: 'medium', name: 'Medium' },
      { value: 'high', name: 'High' },
      { value: 'xhigh', name: 'Xhigh' },
      { value: 'max', name: 'Max' },
    ],
  },
);
export const CLAUDE_META: SessionMeta = withQuotaCapability(CLAUDE_META_BASE);

export const GEMINI_META: SessionMeta = variantMeta(
  'Gemini CLI',
  [
    { value: 'gemini-2.5-pro', name: 'Gemini 2.5 Pro', description: '复杂推理与大上下文' },
    { value: 'gemini-2.5-flash', name: 'Gemini 2.5 Flash', description: '均衡 · 响应更快' },
    { value: 'gemini-2.5-flash-lite', name: 'Gemini 2.5 Flash Lite', description: '轻量快速 · 高频调用' },
  ],
  {
    id: 'thought_level',
    name: 'Thinking level',
    current: 'medium',
    options: [
      { value: 'low', name: 'Low' },
      { value: 'medium', name: 'Medium' },
      { value: 'high', name: 'High' },
    ],
  },
);

export const KIMI_META: SessionMeta = variantMeta(
  'Kimi Code',
  [
    { value: 'kimi-code/k3.1-pro', name: 'K3.1 Pro', description: '默认 · 长上下文与工具调用' },
    { value: 'kimi-code/kimi-for-coding', name: 'K2.8 Preview', description: '预览模型 · 高吞吐编码' },
    { value: 'kimi-code/k3.1-pro-highspeed', name: 'K3.1 Pro Highspeed', description: '更快的 K3.1 Pro' },
    { value: 'MiniMax Token Plan/MiniMax-M3.1-Flash', name: 'MiniMax-M3.1-Flash', description: '轻量快速' },
  ],
  {
    id: 'thinking',
    name: 'Thinking',
    current: 'high',
    options: [
      { value: 'low', name: 'Thinking Low' },
      { value: 'high', name: 'Thinking High' },
      { value: 'max', name: 'Thinking Max' },
    ],
  },
);

export const MINIMAX_META: SessionMeta = variantMeta(
  'MiniMax Code',
  [
    { value: 'minimax/DeepSeek-Flash', name: 'DeepSeek-Flash-1214', description: '默认 · 快速编码' },
    { value: 'minimax/MiniMax-M4', name: 'M4', description: 'MiniMax 最新模型' },
    { value: 'minimax/MiniMax-M3.1-Flash', name: 'M3.1-Flash', description: '轻量快速' },
    { value: 'minimax/MiniMax-M3#thinking', name: 'M3 · thinking', description: '深度思考' },
  ],
  {
    id: 'thinkingEffort',
    name: 'Thinking effort',
    current: 'max',
    options: [
      { value: 'low', name: 'Low' },
      { value: 'medium', name: 'Medium' },
      { value: 'high', name: 'High' },
      { value: 'xhigh', name: 'Xhigh' },
      { value: 'max', name: 'Max' },
      { value: 'default', name: 'Default' },
    ],
  },
);

export const ANTIGRAVITY_META: SessionMeta = variantMeta(
  '反重力',
  [
    { value: 'pro', name: 'Pro', description: '复杂任务与长上下文' },
    { value: 'flash', name: 'Flash', description: '均衡 · 响应更快' },
    { value: 'flash_lite', name: 'Flash Lite', description: '轻量快速' },
  ],
  {
    id: 'effort',
    name: 'Effort',
    current: 'medium',
    options: [
      { value: 'none', name: 'None' },
      { value: 'low', name: 'Low' },
      { value: 'medium', name: 'Medium' },
      { value: 'high', name: 'High' },
      { value: 'xhigh', name: 'Xhigh' },
      { value: 'max', name: 'Max' },
    ],
  },
);

function withQuotaCapability(meta: SessionMeta): SessionMeta {
  return {
    ...meta,
    agentCapabilities: {
      ...(meta.agentCapabilities ?? {}),
      quota: {},
    },
  };
}

export const PROFILES_REVISION = 2;

/** Mock ACP quota/status snapshots for preview agents that advertise the quota capability. */
export function demoQuotaFor(profileId: string, nowMs = Date.now()): ProfileQuota | null {
  const iso = (ms: number) => new Date(ms).toISOString();
  if (profileId === 'profile_codex') {
    return {
      updatedAt: iso(nowMs),
      pools: [
        {
          poolId: 'codex',
          label: 'Codex',
          state: 'available',
          meters: [
            {
              meterId: 'primary',
              label: '5-hour limit',
              usedPercent: 42,
              window: 'PT5H',
              resetsAt: iso(nowMs + 2.2 * HOUR),
              status: 'ok',
            },
            {
              meterId: 'secondary',
              label: 'Weekly limit',
              usedPercent: 68,
              window: 'P7D',
              resetsAt: iso(nowMs + 3.4 * DAY),
              status: 'ok',
            },
          ],
        },
      ],
    };
  }
  if (profileId === 'profile_claude') {
    return {
      updatedAt: iso(nowMs),
      pools: [
        {
          poolId: 'plan',
          label: 'Plan usage',
          state: 'available',
          meters: [
            {
              meterId: 'five_hour',
              label: '5-hour limit',
              usedPercent: 35,
              window: 'PT5H',
              resetsAt: iso(nowMs + 3.1 * HOUR),
              status: 'ok',
            },
            {
              meterId: 'seven_day',
              label: 'Weekly limit',
              usedPercent: 61,
              window: 'P7D',
              resetsAt: iso(nowMs + 4.2 * DAY),
              status: 'ok',
            },
          ],
        },
      ],
    };
  }
  if (profileId === 'profile_opencode') {
    return {
      updatedAt: iso(nowMs),
      pools: [
        {
          poolId: 'opencode-go',
          label: 'OpenCode Go',
          state: 'available',
          meters: [
            {
              meterId: 'rolling',
              label: '5 小时限额',
              usedPercent: 24,
              window: 'PT5H',
              resetsAt: iso(nowMs + 2.6 * HOUR),
              status: 'ok',
            },
            {
              meterId: 'weekly',
              label: '周限额',
              usedPercent: 60,
              window: 'P7D',
              resetsAt: iso(nowMs + 3.6 * DAY),
              status: 'ok',
            },
            {
              meterId: 'monthly',
              label: '月限额',
              usedPercent: 30,
              window: 'P1M',
              resetsAt: iso(nowMs + 12 * DAY),
              status: 'ok',
            },
          ],
        },
      ],
    };
  }
  if (profileId === 'profile_kimi') {
    return {
      updatedAt: iso(nowMs),
      pools: [
        {
          poolId: 'kimi-code',
          label: 'Kimi Code',
          state: 'available',
          meters: [
            {
              meterId: 'limit_5h',
              label: '5 小时限额',
              usedPercent: 18,
              window: 'PT5H',
              resetsAt: iso(nowMs + 2.1 * HOUR),
              status: 'ok',
            },
            {
              meterId: 'limit_7d',
              label: '周限额',
              usedPercent: 64,
              window: 'P7D',
              resetsAt: iso(nowMs + 2.8 * DAY),
              status: 'ok',
            },
          ],
        },
      ],
    };
  }
  if (profileId === 'profile_minimax') {
    return {
      updatedAt: iso(nowMs),
      pools: [
        {
          poolId: 'minimax-token-plan',
          label: 'MiniMax Token Plan',
          state: 'available',
          meters: [
            {
              meterId: 'five_hour',
              label: '5 小时限额',
              usedPercent: 28,
              window: 'PT5H',
              resetsAt: iso(nowMs + 1.8 * HOUR),
              status: 'ok',
            },
            {
              meterId: 'weekly',
              label: '周限额',
              usedPercent: 46,
              window: 'P7D',
              resetsAt: iso(nowMs + 4.5 * DAY),
              status: 'ok',
            },
          ],
        },
      ],
    };
  }
  if (profileId === 'profile_antigravity') {
    return {
      updatedAt: iso(nowMs),
      pools: [
        {
          poolId: 'antigravity-gemini',
          label: 'Gemini Models',
          state: 'available',
          meters: [
            {
              meterId: 'five_hour',
              label: '5 小时限额',
              usedPercent: 0,
              window: 'PT5H',
              resetsAt: iso(nowMs + 3.5 * HOUR),
              status: 'ok',
            },
            {
              meterId: 'weekly',
              label: '周限额',
              usedPercent: 24,
              window: 'P7D',
              resetsAt: iso(nowMs + 3.1 * DAY),
              status: 'ok',
            },
          ],
        },
        {
          poolId: 'antigravity-claude-gpt',
          label: 'Claude and GPT models',
          state: 'available',
          meters: [
            {
              meterId: 'five_hour',
              label: '5 小时限额',
              usedPercent: 0,
              window: 'PT5H',
              resetsAt: iso(nowMs + 3.5 * HOUR),
              status: 'ok',
            },
            {
              meterId: 'weekly',
              label: '周限额',
              usedPercent: 74,
              window: 'P7D',
              resetsAt: iso(nowMs + 2.9 * DAY),
              status: 'ok',
            },
          ],
        },
      ],
    };
  }
  return null;
}

export const DEMO_PROFILES: AgentProfile[] = [
  {
    id: 'profile_opencode',
    name: 'OpenCode',
    description: '本地 OpenCode ACP 代理，适合代码理解、修改与项目级任务。',
    command: 'opencode',
    args: ['acp'],
    env: [],
    proxy: '',
    accent: 'sky',
    enabled: true,
    maxConcurrent: 5,
    cachedMeta: DEMO_META,
    cachedMetaUpdatedAt: ago(1 * HOUR),
    createdAt: ago(12 * DAY),
    updatedAt: ago(12 * DAY),
  },
  {
    id: 'profile_codex',
    name: 'Codex',
    description: '使用内置 Codex ACP 适配器驱动本机 Codex CLI（需已安装并登录 codex）。',
    command: 'codex-acp',
    args: [],
    env: [],
    proxy: '',
    accent: 'lime',
    enabled: true,
    maxConcurrent: 5,
    cachedMeta: CODEX_META,
    cachedMetaUpdatedAt: ago(1 * HOUR),
    createdAt: ago(11 * DAY),
    updatedAt: ago(11 * DAY),
  },
  {
    id: 'profile_claude',
    name: 'Claude Code',
    description: '通过官方 ACP 适配器调用 Claude Code（首次启动会由 npx 自动下载适配器）。',
    command: 'npx',
    args: ['-y', '@agentclientprotocol/claude-agent-acp'],
    env: [],
    proxy: '',
    accent: 'coral',
    enabled: true,
    maxConcurrent: 5,
    cachedMeta: CLAUDE_META,
    cachedMetaUpdatedAt: ago(1 * HOUR),
    createdAt: ago(10 * DAY),
    updatedAt: ago(10 * DAY),
  },
  {
    id: 'profile_gemini',
    name: 'Gemini CLI',
    description: '使用 Gemini CLI 的原生 ACP 模式（gemini --acp）。',
    command: 'gemini',
    args: ['--acp'],
    env: [],
    proxy: '',
    accent: 'violet',
    enabled: true,
    maxConcurrent: 5,
    cachedMeta: GEMINI_META,
    cachedMetaUpdatedAt: ago(1 * HOUR),
    createdAt: ago(9 * DAY),
    updatedAt: ago(9 * DAY),
  },
  {
    id: 'profile_kimi',
    name: 'Kimi Code',
    description: '使用 Kimi Code 原生 ACP 模式（kimi acp，需已安装并登录 Kimi Code CLI）。',
    command: 'kimi',
    args: ['acp'],
    env: [],
    proxy: '',
    accent: 'teal',
    enabled: true,
    maxConcurrent: 5,
    cachedMeta: KIMI_META,
    cachedMetaUpdatedAt: ago(1 * HOUR),
    createdAt: ago(8 * DAY),
    updatedAt: ago(8 * DAY),
  },
  {
    id: 'profile_minimax',
    name: 'MiniMax Code',
    description: '使用 MiniMax Code 原生 ACP 模式（mcode acp，需已安装并登录 MiniMax Code）。',
    command: 'mcode',
    args: ['acp'],
    env: [],
    proxy: '',
    accent: 'rose',
    enabled: true,
    maxConcurrent: 5,
    cachedMeta: MINIMAX_META,
    cachedMetaUpdatedAt: ago(1 * HOUR),
    createdAt: ago(7 * DAY),
    updatedAt: ago(7 * DAY),
  },
  {
    id: 'profile_antigravity',
    name: '反重力',
    description: '使用 Antigravity CLI 原生 ACP 模式（agy acp，需已安装并登录 Antigravity）。',
    command: 'agy',
    args: ['acp'],
    env: [],
    proxy: '',
    accent: 'ink',
    enabled: true,
    maxConcurrent: 5,
    cachedMeta: ANTIGRAVITY_META,
    cachedMetaUpdatedAt: ago(1 * HOUR),
    createdAt: ago(6 * DAY),
    updatedAt: ago(6 * DAY),
  },
];

export const DEMO_BOTS: Bot[] = [
  {
    id: 'bot_atlas',
    name: 'Atlas',
    role: '产品与用户研究搭档',
    avatar: '🧭',
    accent: 'lime',
    projectPath: '~/Nookmoor/atlas-research',
    modelId: 'profile_opencode',
    protocol: [
      '你是 Atlas，团队里的产品研究搭档。你以当前项目目录作为长期记忆，所有判断都要回到项目里的资料与约束。',
      '',
      '面对任务时：',
      '1. 先快速浏览项目结构与 README / AGENTS.md，确认事实依据；',
      '2. 给出结构清晰、可落地的结论，优先使用小标题与要点；',
      '3. 遇到不确定的信息明确标注假设，不编造数据；',
      '4. 最终只交付结果摘要、关键依据和下一步建议，不粘贴大段执行日志。',
    ].join('\n'),
    createdAt: ago(28 * DAY),
    updatedAt: ago(2 * HOUR),
  },
  {
    id: 'bot_forge',
    name: 'Forge',
    role: '前端工程与体验实现',
    avatar: '🛠️',
    accent: 'sky',
    projectPath: '~/Nookmoor/aurora-web',
    modelId: 'profile_opencode',
    protocol: [
      '你是 Forge，负责 Aurora Web 的前端实现与体验打磨。项目目录就是你的记忆与工作区。',
      '',
      '执行任务时：',
      '1. 遵循项目里的 AGENTS.md 与现有代码风格，改动尽量小而完整；',
      '2. 涉及写入文件或运行命令时，直接推进并记录关键改动；',
      '3. 完成后用 3-5 条要点总结改动、验证方式与遗留风险，必要时列出关键文件路径。',
    ].join('\n'),
    createdAt: ago(24 * DAY),
    updatedAt: ago(1 * HOUR),
  },
  {
    id: 'bot_muse',
    name: 'Muse',
    role: '内容策略与品牌表达',
    avatar: '✍️',
    accent: 'coral',
    projectPath: '~/Nookmoor/muse-studio',
    modelId: 'profile_opencode',
    protocol: [
      '你是 Muse，负责内容策略与品牌表达。请先阅读项目里的品牌手册与历史文案，保持语气一致。',
      '',
      '交付时优先给出可以直接使用的成稿，并简短说明每一版背后的思路。避免空洞的形容词和套话。',
    ].join('\n'),
    createdAt: ago(19 * DAY),
    updatedAt: ago(5 * HOUR),
  },
];

const atlasFinishedSteps: ToolStep[] = [
  {
    toolCallId: 'seed_atlas_1',
    title: '读取 AGENTS.md 与项目结构',
    kind: 'read',
    status: 'completed',
    locations: [{ path: '~/Nookmoor/atlas-research/AGENTS.md' }],
    rawOutput: '发现 6 份研究资料与 2 份访谈记录',
  },
  {
    toolCallId: 'seed_atlas_2',
    title: '检索用户访谈中的高频痛点',
    kind: 'search',
    status: 'completed',
    rawInput: { query: '痛点 信任 本地 交付' },
    rawOutput: '9 份访谈中，7 份提到资料锁定顾虑，6 份提到 AI 总结缺少出处',
  },
  {
    toolCallId: 'seed_atlas_3',
    title: '阅读竞品笔记 research/competitors.md',
    kind: 'read',
    status: 'completed',
    locations: [{ path: '~/Nookmoor/atlas-research/research/competitors.md' }],
    rawOutput: '梳理了 Notion AI、Mem、Reflect 与 Obsidian 插件生态',
  },
  {
    toolCallId: 'seed_atlas_4',
    title: '归纳差异化机会并排序',
    kind: 'think',
    status: 'completed',
    rawOutput: '输出 3 个机会点，并按用户价值 × 实现成本排序',
  },
];

const atlasPlan: PlanEntry[] = [
  { content: '确认项目背景与研究资料范围', priority: 'high', status: 'completed' },
  { content: '归纳用户访谈中的高频信号', priority: 'high', status: 'completed' },
  { content: '对照竞品找到空白地带', priority: 'medium', status: 'completed' },
  { content: '输出带优先级的切入建议', priority: 'high', status: 'completed' },
];

const forgeFinishedSteps: ToolStep[] = [
  {
    toolCallId: 'seed_forge_1',
    title: '读取 AGENTS.md 与页面入口',
    kind: 'read',
    status: 'completed',
    locations: [{ path: '~/Nookmoor/aurora-web/src/pages/home.tsx' }, { path: '~/Nookmoor/aurora-web/src/styles/home.css' }],
  },
  {
    toolCallId: 'seed_forge_2',
    title: '记录 1440 / 1024 / 390 三档当前布局',
    kind: 'search',
    status: 'completed',
    rawOutput: 'Hero 在 1024px 以下标题与插画重叠，390px 下 CTA 换行拥挤',
  },
  {
    toolCallId: 'seed_forge_3',
    title: '重构 Hero 栅格与流体字号',
    kind: 'edit',
    status: 'completed',
    locations: [{ path: '~/Nookmoor/aurora-web/src/pages/home.tsx' }, { path: '~/Nookmoor/aurora-web/src/styles/home.css' }],
    rawOutput: '改用 12 列栅格 + clamp() 字号，移动端改为单列堆叠',
  },
  {
    toolCallId: 'seed_forge_4',
    title: '运行 pnpm build 验证',
    kind: 'execute',
    status: 'completed',
    rawOutput: 'vite build 通过，产物 184 kB gzip',
  },
];

const forgeErrorSteps: ToolStep[] = [
  {
    toolCallId: 'seed_forge_err_1',
    title: '定位 Safari 导航闪烁相关样式',
    kind: 'search',
    status: 'completed',
    locations: [{ path: '~/Nookmoor/aurora-web/src/components/site-nav.tsx' }],
  },
  {
    toolCallId: 'seed_forge_err_2',
    title: '读取 site-nav.tsx',
    kind: 'read',
    status: 'failed',
    rawOutput: 'Agent 进程在读取文件时意外退出',
  },
];

const museSteps: ToolStep[] = [
  {
    toolCallId: 'seed_muse_1',
    title: '读取品牌手册与历史发布文案',
    kind: 'read',
    status: 'completed',
    locations: [{ path: '~/Nookmoor/muse-studio/brand/voice.md' }, { path: '~/Nookmoor/muse-studio/launch/previous.md' }],
  },
  {
    toolCallId: 'seed_muse_2',
    title: '生成并筛选候选标题',
    kind: 'think',
    status: 'completed',
    rawOutput: '从 12 条候选标题中保留 3 条，分别强调秩序、速度与掌控感',
  },
];

export function synthesizeTaskMessages(
  task: Pick<
    Task,
    | 'id'
    | 'prompt'
    | 'result'
    | 'error'
    | 'status'
    | 'steps'
    | 'plan'
    | 'permissionHistory'
    | 'attachments'
    | 'createdAt'
    | 'updatedAt'
    | 'finishedAt'
    | 'durationMs'
    | 'usage'
    | 'agentName'
    | 'stopReason'
  >,
): ChatMessage[] {
  const messages: ChatMessage[] = [];
  if (task.prompt.trim()) {
    messages.push({
      id: `${task.id}_user`,
      role: 'user',
      content: task.prompt,
      createdAt: task.createdAt,
      attachments: task.attachments?.length ? task.attachments : undefined,
    });
  }
  const hasAssistant =
    !!task.result?.trim() ||
    !!task.error ||
    !!task.steps?.length ||
    ['done', 'error', 'cancelled'].includes(task.status);
  if (hasAssistant) {
    const status: ChatMessage['status'] =
      task.status === 'error' ? 'error' : task.status === 'cancelled' ? 'cancelled' : 'done';
    messages.push({
      id: `${task.id}_assistant`,
      role: 'assistant',
      content: task.result ?? '',
      createdAt: task.finishedAt ?? task.updatedAt,
      steps: task.steps?.length ? task.steps : undefined,
      plan: task.plan?.length ? task.plan : undefined,
      permissionHistory: task.permissionHistory?.length ? task.permissionHistory : undefined,
      status,
      error: task.error ?? undefined,
      stopReason: task.stopReason ?? undefined,
      durationMs: task.durationMs ?? undefined,
      usage: task.usage ?? undefined,
      agentName: task.agentName ?? undefined,
      modelName: status === 'error' ? undefined : 'OpenCode 标准',
    });
  }
  return messages;
}

function seedTask(partial: Partial<Task> & Pick<Task, 'id' | 'botId' | 'title' | 'prompt' | 'status'>): Task {
  const createdAt = partial.createdAt ?? ago(2 * HOUR);
  const durationMs = partial.durationMs ?? 18_400;
  const startedAt = partial.startedAt ?? createdAt;
  const finishedAt =
    partial.finishedAt ??
    (partial.status === 'done' || partial.status === 'review' || partial.status === 'error' ? ago(90 * MIN) : null);
  const task: Task = {
    modelId: 'profile_opencode',
    createdAt,
    updatedAt: partial.updatedAt ?? finishedAt ?? createdAt,
    startedAt,
    finishedAt,
    result: '',
    error: null,
    stopReason: partial.status === 'done' || partial.status === 'review' ? 'end_turn' : null,
    durationMs,
    usage: { inputTokens: 18_420, outputTokens: 1_630, totalTokens: 20_050 },
    steps: [],
    plan: [],
    pendingPermission: null,
    permissionHistory: [],
    attachments: [],
    messages: [],
    meta: DEMO_META,
    sessionId: `seed-session-${partial.id}`,
    agentName: 'OpenCode',
    ...partial,
  };
  task.messages = synthesizeTaskMessages(task);
  return task;
}

export const DEMO_TASKS: Task[] = [
  seedTask({
    id: 'task_atlas_opportunities',
    botId: 'bot_atlas',
    title: '梳理 AI 笔记产品的差异化切入点',
    prompt:
      '阅读项目里的竞品笔记与用户访谈，梳理我们在 AI 笔记方向可以切入的 3 个差异化机会，并给出优先级建议。',
    status: 'done',
    createdAt: ago(2 * HOUR + 25 * MIN),
    startedAt: ago(2 * HOUR + 25 * MIN),
    finishedAt: ago(2 * HOUR + 6 * MIN),
    durationMs: 18_400,
    steps: atlasFinishedSteps,
    plan: atlasPlan,
    usage: { inputTokens: 18_420, outputTokens: 1_630, totalTokens: 20_050 },
    result: [
      '## 结论',
      '',
      '与其在「全能 AI 笔记」上和 Notion、Mem 正面竞争，我们更适合从 **「研究型用户的第二大脑」** 切入：先把「收集 → 提炼 → 产出」这条链路做顺，而不是继续堆叠生成功能。',
      '',
      '### 三个差异化机会',
      '',
      '| 机会 | 用户信号 | 优先级 |',
      '| --- | --- | --- |',
      '| **本地优先的项目记忆** | 访谈中 7/9 的用户担心资料被锁定在云端 | P0 |',
      '| **来源可追溯的结论卡片** | 用户不信任没有出处的 AI 总结 | P0 |',
      '| **从笔记直接生成交付物** | 访谈里最花时间的环节是「把笔记变成汇报」 | P1 |',
      '',
      '### 建议的下一步',
      '',
      '1. 用两周做一个 **只读项目记忆 + 带引用的结论卡片** 原型，验证用户是否愿意把真实项目资料放进来。',
      '2. 在访谈中补充测试「一键导出周报」的付费意愿，再决定是否投入 P1。',
      '3. 暂缓通用写作助手：它与现有产品同质化严重，也无法复用我们的本地项目优势。',
      '',
      '> 关键依据：`research/interviews-2026-q4.md`、`research/competitors.md`、`README.md`',
    ].join('\n'),
  }),
  seedTask({
    id: 'task_atlas_interview',
    botId: 'bot_atlas',
    title: '整理用户访谈里的核心痛点',
    prompt: '把 research 目录下最近的用户访谈整理成一页痛点摘要，标注出现频次最高的三个问题。',
    status: 'done',
    createdAt: ago(DAY + 3 * HOUR),
    startedAt: ago(DAY + 3 * HOUR),
    finishedAt: ago(DAY + 2 * HOUR + 52 * MIN),
    durationMs: 21_800,
    plan: atlasPlan,
    steps: atlasFinishedSteps.slice(0, 3).map((s, i) => ({ ...s, toolCallId: `seed_atlas_int_${i}` })),
    usage: { inputTokens: 15_210, outputTokens: 1_180, totalTokens: 16_390 },
    result: [
      '## 一页摘要',
      '',
      '最近 6 场访谈（4 位产品经理、2 位独立研究者）反复提到三个问题：',
      '',
      '1. **资料收进来之后就「沉底」了**（5/6）—— 收藏很快，但真正写作时找不到当时的上下文。',
      '2. **AI 总结无法追溯来源**（4/6）—— 用户需要知道结论来自哪一段原始记录。',
      '3. **从笔记到交付物断层**（4/6）—— 周报、方案仍需要手动复制粘贴到另一个工具。',
      '',
      '**建议**：下一轮访谈重点验证「带引用的结论卡片」是否能提升用户对 AI 总结的信任度。',
    ].join('\n'),
  }),
  seedTask({
    id: 'task_forge_hero',
    botId: 'bot_forge',
    title: '重构首页 Hero 区域的响应式布局',
    prompt: '首页 Hero 在 1024px 以下会和插画重叠，移动端 CTA 也挤在一起。请重构 Hero 区域的响应式布局，保持现有视觉风格。',
    status: 'done',
    createdAt: ago(4 * HOUR),
    startedAt: ago(4 * HOUR),
    finishedAt: ago(3 * HOUR + 45 * MIN),
    durationMs: 152_000,
    steps: forgeFinishedSteps,
    plan: [
      { content: '复现三档视口下的布局问题', priority: 'high', status: 'completed' },
      { content: '调整 Hero 栅格与流体字号', priority: 'high', status: 'completed' },
      { content: '运行构建并核对断点', priority: 'medium', status: 'completed' },
    ],
    permissionHistory: [
      {
        requestId: 'seed_perm_forge',
        toolCall: {
          toolCallId: 'seed_forge_3',
          title: '重构 Hero 栅格与流体字号',
          kind: 'edit',
          locations: [{ path: '~/Nookmoor/aurora-web/src/pages/home.tsx' }, { path: '~/Nookmoor/aurora-web/src/styles/home.css' }],
        },
        options: [
          { optionId: 'allow_once', name: '允许一次', kind: 'allow_once' },
          { optionId: 'reject_once', name: '拒绝', kind: 'reject_once' },
        ],
        createdAt: ago(3 * HOUR + 48 * MIN),
        decision: {
          requestId: 'seed_perm_forge',
          optionId: 'allow_once',
          optionName: '允许一次',
          decidedAt: ago(3 * HOUR + 48 * MIN + 8_000),
        },
      },
    ],
    usage: { inputTokens: 26_380, outputTokens: 2_940, totalTokens: 29_320 },
    result: [
      '已完成首页 Hero 区域的响应式重构，视觉风格保持不变。',
      '',
      '### 完成内容',
      '- 将 Hero 容器改为 **12 列 CSS Grid**，在 `≤ 1080px` 时切换为上下堆叠布局，标题与插画不再重叠。',
      '- 标题字号改为 `clamp(2.25rem, 5.2vw, 4.75rem)`，中屏过渡更平滑。',
      '- 移动端 CTA 改为全宽纵向排列，主按钮保持视觉优先。',
      '',
      '### 关键改动',
      '- `src/pages/home.tsx`：拆分 Hero 内容区与插画区，补充语义化结构。',
      '- `src/styles/home.css`：新增 `1080px`、`720px` 两档断点与流体字号。',
      '',
      '### 验证',
      '- `pnpm build` 通过，无新增告警。',
      '- 人工检查 1440 / 1024 / 390 三档视口，布局与文案顺序正常。',
    ].join('\n'),
  }),
  seedTask({
    id: 'task_forge_safari',
    botId: 'bot_forge',
    title: '修复移动端导航在 Safari 下的闪烁问题',
    prompt: '有用户反馈移动端顶部导航在 iOS Safari 滚动时会间歇性闪烁，请定位原因并修复。',
    status: 'error',
    createdAt: ago(50 * MIN),
    startedAt: ago(50 * MIN),
    finishedAt: ago(48 * MIN),
    durationMs: 94_000,
    steps: forgeErrorSteps,
    plan: [
      { content: '定位闪烁相关的样式与脚本', priority: 'high', status: 'in_progress' },
      { content: '修复并验证', priority: 'high', status: 'pending' },
    ],
    usage: null,
    error: 'Agent 进程在读取文件时意外退出（exit code 1）。项目文件未发生改动，可以直接重新执行。',
    result: '',
    stopReason: 'error',
  }),
  seedTask({
    id: 'task_muse_headline',
    botId: 'bot_muse',
    title: '为 Aurora 新品发布写 3 版主标题',
    prompt: '围绕「让复杂的项目重新变得清晰」这一主题，写 3 版新品发布主标题，语气克制、有画面感，不要使用夸张的营销词。',
    status: 'done',
    createdAt: ago(5 * HOUR + 20 * MIN),
    startedAt: ago(5 * HOUR + 20 * MIN),
    finishedAt: ago(5 * HOUR + 5 * MIN),
    durationMs: 11_200,
    steps: museSteps,
    plan: [
      { content: '对齐品牌语气与禁用词', priority: 'medium', status: 'completed' },
      { content: '产出并筛选三版标题', priority: 'high', status: 'completed' },
    ],
    usage: { inputTokens: 8_420, outputTokens: 720, totalTokens: 9_140 },
    result: [
      '### 三版主标题',
      '',
      '**01 · 强调秩序**',
      '> 让纷乱的项目，重新各归其位。',
      '',
      '副标题：Aurora 把散落的进展、决策与文件，收进一张清晰的地图。',
      '',
      '**02 · 强调掌控感**',
      '> 复杂没有消失，只是终于看得清了。',
      '',
      '副标题：从第一行需求到最后一次交付，Aurora 让你始终知道事情进行到了哪里。',
      '',
      '**03 · 强调节奏**',
      '> 少一点追问，多一点进展。',
      '',
      '副标题：让项目自己讲清楚现状，把时间留给真正重要的决定。',
      '',
      '### 选择建议',
      '- 发布会主视觉推荐 **01**：意象与 Aurora 的「晨光 / 秩序」品牌资产最一致。',
      '- 社媒传播推荐 **03**：更口语，适合作为信息流的第一句话。',
    ].join('\n'),
  }),
];

const seedConversationMessages = (): ChatMessage[] => [
  {
    id: 'msg_conv_1_user',
    role: 'user',
    content:
      '我们在做一个桌面端 Agent 工作台，Tauri 2 和 Electron 该怎么选？主要诉求是安装包小、内存占用低，并且需要能启动本地的 CLI Agent 进程。',
    createdAt: ago(3 * HOUR + 12 * MIN),
  },
  {
    id: 'msg_conv_1_assistant',
    role: 'assistant',
    content: [
      '按你的诉求，**优先选 Tauri 2**。可以把决策拆成三层看：',
      '',
      '### 1. 体积与内存',
      '- Tauri 使用系统 WebView，macOS 安装包通常可以控制在 **10–25 MB**，而 Electron 往往从 90 MB 起步。',
      '- 但 WebView 的差异意味着你需要多测一轮 Safari / WebView2 的 CSS 兼容性。',
      '',
      '### 2. 本地进程管理',
      '- Tauri 的 Rust 后端用 `tokio::process` 管理 ACP Agent 子进程很顺手，stdin/stdout 的 JSON-RPC 流可以直接在 Rust 侧做路由。',
      '- Electron 的 Node 生态更熟，写进程胶水更快，但打包体积和内存成本更高。',
      '',
      '### 3. 什么时候反而选 Electron',
      '- 强依赖 Chromium 独有行为、或需要复杂 Node 原生模块时，Electron 的确定性更值钱。',
      '',
      '> 建议：用 Tauri 2 起项目，把 ACP 连接层放在 Rust，前端专注界面。把 WebView 兼容性纳入常规回归即可。',
    ].join('\n'),
    createdAt: ago(3 * HOUR + 11 * MIN),
    status: 'done',
    stopReason: 'end_turn',
    durationMs: 8_400,
    agentName: 'OpenCode',
    agentId: 'profile_opencode',
    modelName: 'OpenCode 标准',
    usage: { inputTokens: 3_240, outputTokens: 510, totalTokens: 3_750 },
    steps: [
      {
        toolCallId: 'seed_conv_1_tool',
        title: '检索桌面框架对比笔记',
        kind: 'search',
        status: 'completed',
        rawOutput: '对比了体积、内存、进程管理与 WebView 兼容性',
      },
    ],
  },
  {
    id: 'msg_conv_2_user',
    role: 'user',
    content: '帮我把这段周报改写得更简洁、更有重点：本周我主要负责了首页改版，和设计同学对齐了三轮方案，最后完成了开发并上线，另外还顺手修了两个线上小问题。',
    createdAt: ago(DAY + 2 * HOUR),
  },
  {
    id: 'msg_conv_2_assistant',
    role: 'assistant',
    content: [
      '**改写版**',
      '',
      '> 本周完成首页改版：与设计对齐 3 轮方案后完成开发并上线；同时修复 2 个线上问题。',
      '',
      '如果周报需要体现影响而非动作，可以用这一版：',
      '',
      '> 主导首页改版上线（3 轮方案对齐），并清理 2 个线上问题，页面体验与稳定性同步提升。',
    ].join('\n'),
    createdAt: ago(DAY + 2 * HOUR - 1 * MIN),
    status: 'done',
    stopReason: 'end_turn',
    durationMs: 4_200,
    agentName: 'OpenCode',
    agentId: 'profile_opencode',
    modelName: 'OpenCode 标准',
    usage: { inputTokens: 1_180, outputTokens: 210, totalTokens: 1_390 },
  },
];

const seedConversations = (): Conversation[] => [
  {
    id: 'conv_tauri',
    title: '对比 Tauri 2 与 Electron 的取舍',
    modelId: 'profile_opencode',
    messages: seedConversationMessages().slice(0, 2),
    meta: DEMO_META,
    createdAt: ago(3 * HOUR + 12 * MIN),
    updatedAt: ago(3 * HOUR + 11 * MIN),
  },
  {
    id: 'conv_weekly',
    title: '把这段周报改写得更简洁',
    modelId: 'profile_opencode',
    messages: seedConversationMessages().slice(2),
    meta: DEMO_META,
    createdAt: ago(DAY + 2 * HOUR),
    updatedAt: ago(DAY + 2 * HOUR - 1 * MIN),
  },
];

export function createSeedData(dataDir = 'Browser preview · localStorage'): AppData {
  return {
    schemaVersion: 1,
    bots: DEMO_BOTS.map((b) => ({ ...b })),
    tasks: DEMO_TASKS.map((t) => ({ ...t })),
    conversations: seedConversations(),
    botChats: {
      bot_atlas: {
        updatedAt: ago(1 * HOUR + 20 * MIN),
        meta: DEMO_META,
        messages: [
          {
            id: 'msg_bot_atlas_1',
            role: 'user',
            content: '结合项目里的访谈记录，现在最值得验证的假设是什么？',
            createdAt: ago(1 * HOUR + 22 * MIN),
          },
          {
            id: 'msg_bot_atlas_2',
            role: 'assistant',
            content: [
              '最值得先验证的是这个假设：',
              '',
              '> **如果 AI 给出的每条结论都能一键回到原始访谈或笔记，用户会愿意把真实项目资料放进本地工作区。**',
              '',
              '它同时击中了访谈里最强的两个信号：**对资料锁定的顾虑（7/9）** 与 **对无出处总结的不信任（6/9）**，而且可以直接用两周内的原型验证。',
              '',
              '建议下一步把它拆成一个可证伪的实验：给 5 位受访者一个带引用的结论卡片原型，观察他们是否会在下一次真实写作任务中主动打开它。',
            ].join('\n'),
            createdAt: ago(1 * HOUR + 20 * MIN),
            status: 'done',
            stopReason: 'end_turn',
            durationMs: 6_300,
            agentName: 'OpenCode',
            agentId: 'profile_opencode',
            modelName: 'OpenCode 标准',
            usage: { inputTokens: 2_480, outputTokens: 360, totalTokens: 2_840 },
            steps: [
              {
                toolCallId: 'seed_bot_atlas_tool',
                title: '读取访谈摘要与机会清单',
                kind: 'read',
                status: 'completed',
                locations: [{ path: '~/Nookmoor/atlas-research/research/interviews-2026-q4.md' }],
              },
            ],
          },
        ],
      },
      bot_forge: { updatedAt: ago(24 * DAY), messages: [], meta: null },
      bot_muse: { updatedAt: ago(24 * DAY), messages: [], meta: null },
    },
    profiles: DEMO_PROFILES.map((p) => ({ ...p })),
    profileQuotas: Object.fromEntries(
      DEMO_PROFILES.map((p) => [p.id, demoQuotaFor(p.id)]).filter(
        (entry): entry is [string, ProfileQuota] => entry[1] !== null,
      ),
    ),
    settings: {
      defaultModelId: 'profile_opencode',
      notifications: true,
      autoOpenTaskDetail: false,
      profilesRevision: PROFILES_REVISION,
    },
    meta: {
      dataDir,
      runtime: 'web',
      version: '0.1.0',
      desktop: false,
    },
  };
}
