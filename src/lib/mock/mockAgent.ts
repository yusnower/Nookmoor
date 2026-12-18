import type {
  AcpEvent,
  AcpTarget,
  ChildAgent,
  ChildAgentStatus,
  ConfigOption,
  PermissionDecision,
  PermissionOption,
  PermissionRecord,
  PlanEntry,
  SessionMeta,
  ToolCallPreview,
  ToolStep,
  UsageInfo,
} from '../../types';
import { projectNameFromPath, truncate } from '../format';

export type MockMode = 'chat' | 'task' | 'bot_chat';

export interface MockTurnInput {
  target: AcpTarget;
  mode: MockMode;
  profileName: string;
  prompt: string;
  projectPath?: string | null;
  botName?: string | null;
  botRole?: string | null;
  meta: SessionMeta;
  attachmentNames: string[];
}

export interface MockTurnHooks {
  emit: (event: AcpEvent) => void;
  isCancelled: () => boolean;
  sleep: (ms: number) => Promise<void>;
  requestPermission: (toolCall: ToolCallPreview, options: PermissionOption[]) => Promise<PermissionDecision>;
}

export interface MockTurnResult {
  text: string;
  reasoning: string;
  steps: ToolStep[];
  plan: PlanEntry[];
  permissionHistory: PermissionRecord[];
  decisions: PermissionDecision[];
  subagents: ChildAgent[];
  stopReason: 'end_turn' | 'cancelled';
  usage: UsageInfo | null;
  durationMs: number;
  modelName: string;
}

function configValue(meta: SessionMeta, id: string, fallback: string): string {
  const values = meta.configValues ?? {};
  if (typeof values[id] === 'string') return values[id] as string;
  const option = (meta.configOptions ?? []).find((o) => o.id === id);
  return typeof option?.currentValue === 'string' ? option.currentValue : fallback;
}

function weightValue(meta: SessionMeta): string {
  const option = (meta.configOptions ?? []).find(
    (o) => o.category === 'thought_level' || ['effort', 'reasoning_effort', 'thought_level'].includes(o.id),
  );
  if (option && typeof option.currentValue === 'string') return option.currentValue;
  return configValue(meta, 'thought_level', 'medium');
}

export function effectiveDemoMeta(base?: SessionMeta | null): SessionMeta {
  const defaults = [
    {
      id: 'model',
      name: '模型',
      description: '为本次会话选择模型（预览）',
      category: 'model',
      type: 'select' as const,
      options: [
        { value: 'demo-2.5', name: 'OpenCode 标准', description: '均衡 · 适合大多数任务' },
        { value: 'demo-2.5-pro', name: 'OpenCode 增强', description: '深度推理 · 更完整的分析' },
        { value: 'demo-mini', name: 'OpenCode 轻量', description: '轻量快速 · 适合简单问答' },
      ],
    },
    {
      id: 'thought_level',
      name: '思考强度',
      category: 'thought_level',
      type: 'select' as const,
      options: [
        { value: 'low', name: '低' },
        { value: 'medium', name: '中' },
        { value: 'high', name: '高' },
      ],
    },
    {
      id: 'mode',
      name: '工作模式',
      category: 'mode',
      type: 'select' as const,
      options: [
        { value: 'balanced', name: '均衡' },
        { value: 'deep', name: '深度' },
        { value: 'fast', name: '快速' },
      ],
    },
  ];
  const defaultsMap: Record<string, string> = { model: 'demo-2.5', thought_level: 'medium', mode: 'balanced' };
  const saved = base?.configValues ?? {};
  const baseOptions = base?.configOptions ?? [];
  const optionValues = (options: Array<{ value: string } | { options: Array<{ value: string }> }>) =>
    options.flatMap((entry) => ('options' in entry ? entry.options.map((o) => o.value) : [entry.value]));

  const pickBaseOption = (opt: (typeof defaults)[number]): ConfigOption | undefined => {
    if (opt.id === 'thought_level') {
      return baseOptions.find(
        (o) =>
          o.id === opt.id ||
          o.category === 'thought_level' ||
          /effort|thought|reasoning/i.test(o.id),
      );
    }
    return baseOptions.find((o) => o.id === opt.id || (!!opt.category && o.category === opt.category));
  };

  const configOptions: ConfigOption[] = defaults.map((opt) => {
    const fromBase = pickBaseOption(opt);
    const optionId = fromBase?.id ?? opt.id;
    const options = fromBase?.options?.length ? fromBase.options : opt.options;
    const values = optionValues(options);
    const candidates = [saved[optionId], saved[opt.id], fromBase?.currentValue, defaultsMap[opt.id]];
    const currentValue =
      candidates.find((value): value is string => typeof value === 'string' && values.includes(value)) ??
      values[0] ??
      defaultsMap[opt.id];
    return {
      ...opt,
      id: optionId,
      name: fromBase?.name ?? opt.name,
      options,
      currentValue,
    };
  });
  const configValues: Record<string, string | boolean> = {};
  for (const opt of configOptions) configValues[opt.id] = opt.currentValue;
  return {
    configOptions,
    configValues,
    agentName: base?.agentName ?? 'OpenCode',
    agentVersion: base?.agentVersion ?? 'preview',
    agentCapabilities: base?.agentCapabilities ?? {
      loadSession: false,
      promptCapabilities: { image: true, embeddedContext: true },
    },
    profileId: base?.profileId ?? null,
  };
}

const GREETING_RE = /^(你好|您好|hi|hello|hey|嗨|在吗|早上好|晚上好)[!！。.\s]*$/i;
const WRITE_RE =
  /(修复|重构|实现|创建文件|写入|改一下|改成|替换|落地页|写一个组件|写个组件|加一个|加上|删除|重命名|优化.{0,6}(布局|样式|代码|性能)|bug|报错)/i;
const RESEARCH_RE = /(分析|梳理|研究|调研|对比|评估|判断|建议|方案|机会|竞品|访谈|痛点)/;
const WRITING_RE = /(标题|文案|slogan|口号|发布|周报|改写|润色|稿|推文|介绍语)/i;

function shouldWrite(input: MockTurnInput): boolean {
  const p = input.prompt;
  if (GREETING_RE.test(p.trim())) return false;
  const role = input.botRole ?? '';
  const engineeringBot = /前端|工程|开发|代码/.test(role);
  if (input.mode === 'chat') {
    return /(帮我|请|直接).{0,8}(写|改|做|实现|重构|修复|创建|生成).{0,12}(页面|组件|代码|文件|样式|函数|落地页|bug|问题)|落地页|修复.{0,8}(bug|问题|报错)/i.test(
      p,
    );
  }
  if (input.mode === 'bot_chat') {
    return engineeringBot && WRITE_RE.test(p) && !RESEARCH_RE.test(p);
  }
  // task mode
  if (engineeringBot) {
    if (RESEARCH_RE.test(p) && !/(修复|重构|实现|落地页|代码|组件|样式|页)/.test(p)) return false;
    return true;
  }
  return WRITE_RE.test(p) && !WRITING_RE.test(p);
}

function isShortChat(input: MockTurnInput): boolean {
  if (input.mode === 'task') return false;
  const p = input.prompt.trim();
  return GREETING_RE.test(p) || p.length <= 6;
}

function modelLabel(meta: SessionMeta): string {
  const opts = meta.configOptions ?? [];
  const modelOpt = opts.find((o) => o.id === 'model' || o.category === 'model');
  if (modelOpt && typeof modelOpt.currentValue === 'string') {
    for (const entry of modelOpt.options ?? []) {
      if ('options' in entry) {
        const found = entry.options.find((o) => o.value === modelOpt.currentValue);
        if (found) return found.name;
      } else if (entry.value === modelOpt.currentValue) {
        return entry.name;
      }
    }
  }
  return 'OpenCode 标准';
}

function buildReasoning(input: MockTurnInput, write: boolean): string {
  const level = weightValue(input.meta);
  const project = projectNameFromPath(input.projectPath ?? '');
  const base = write
    ? `先确认 ${project || '当前项目'} 的规范与现有实现，再按“定位 → 改动 → 验证”的顺序推进，控制改动范围并保留可回滚路径。`
    : `先回到 ${project || '当前项目'} 的资料里确认事实，再把用户目标压缩成几条可以直接行动的结论，避免泛泛而谈。`;
  if (level === 'low' || level === 'none' || level === 'minimal') return base.split('。')[0] + '。';
  if (['high', 'xhigh', 'max', 'ultra', 'persistent'].includes(level)) {
    return `${base}\n\n检查要点：结论是否有项目资料支撑；是否区分了事实与假设；最终交付是否足够简洁、可以直接使用。`;
  }
  return base;
}

function simpleGreetingReply(input: MockTurnInput): string {
  const project = projectNameFromPath(input.projectPath ?? '');
  if (input.mode === 'bot_chat') {
    return `你好，我是 **${input.botName ?? input.profileName}**。我以本地项目 \`${project || '当前目录'}\` 作为记忆，可以帮你查资料、做判断，或者把任务交给任务面板执行。`;
  }
  return `你好，我是 **${input.profileName}**。今天想一起处理什么？可以直接提问、添加附件，或者在下方切换模型/代理。`;
}

function formatAttachmentsNote(input: MockTurnInput): string {
  if (!input.attachmentNames.length) return '';
  return `\n\n> 已结合附件：${input.attachmentNames.map((n) => `\`${n}\``).join('、')}`;
}

function writeResult(input: MockTurnInput, decision: PermissionDecision | null): string {
  const project = projectNameFromPath(input.projectPath ?? '');
  const promptExcerpt = truncate(input.prompt, 46);
  const rejected = !!decision?.cancelled || /reject|deny/i.test(decision?.optionId ?? '');
  const targetFile =
    input.mode === 'task'
      ? `${project || 'project'}/src/features/update.tsx`
      : `${project || 'project'}/src/app/page.tsx`;

  if (rejected) {
    return [
      '### 任务结果',
      '',
      `我没有执行写入操作，**${project || '项目'}** 中的文件保持原样。`,
      '',
      '### 当前进展',
      `- 已经定位到需要调整的位置：\`${targetFile}\`。`,
      '- 变更方案与验证步骤已经准备好，只差文件写入授权。',
      '',
      '### 建议',
      '如果希望继续，可以重新执行任务并在权限请求出现时选择「允许一次」。',
      formatAttachmentsNote(input),
    ].join('\n');
  }

  return [
    `已完成任务：**${promptExcerpt}**。`,
    '',
    '### 完成内容',
    `- 在 \`${targetFile}\` 中完成核心改动，保持与现有结构和代码风格一致。`,
    '- 补充了边界状态处理，并为主流程添加了必要的注释说明。',
    '- 更新了相关的样式/类型定义，没有引入新的依赖。',
    '',
    '### 验证',
    '- 运行构建与类型检查，全部通过。',
    '- 检查关键交互路径，行为符合预期，未发现回归问题。',
    '',
    '### 说明',
    `- 本次变更范围控制在任务描述内，未改动无关文件。${formatAttachmentsNote(input)}`,
  ].join('\n');
}

function researchResult(input: MockTurnInput): string {
  const p = input.prompt;
  if (/访谈|痛点/.test(p)) {
    return [
      '## 访谈痛点摘要',
      '',
      '综合项目里的访谈记录，出现频次最高的三个问题：',
      '',
      '1. **资料收进来之后「沉底」**（5/6）—— 收藏很快，真正写作时却找不到当时的上下文。',
      '2. **AI 总结缺少出处**（4/6）—— 用户需要能回到原始记录验证结论。',
      '3. **从笔记到交付物断层**（4/6）—— 周报、方案仍然靠手动复制粘贴。',
      '',
      '**优先级建议**：先解决「可追溯」，它同时影响信任与复用率；「自动成稿」可以作为第二步。',
      formatAttachmentsNote(input),
    ].join('\n');
  }
  if (/竞品|机会|切入|差异化/.test(p)) {
    return [
      '## 结论',
      '',
      '与其在「全能 AI 笔记」上正面竞争，更适合从 **研究型用户的第二大脑** 切入，把「收集 → 提炼 → 产出」做顺。',
      '',
      '### 三个机会点',
      '| 机会 | 依据 | 优先级 |',
      '| --- | --- | --- |',
      '| **本地优先的项目记忆** | 7/9 受访者担心资料被锁定 | P0 |',
      '| **带来源引用的结论卡片** | 用户不信任没有出处的总结 | P0 |',
      '| **从笔记直接生成交付物** | 把笔记变成汇报最耗时 | P1 |',
      '',
      '### 下一步',
      '1. 两周内验证「只读项目记忆 + 带引用的结论卡片」原型。',
      '2. 在下一轮访谈中测试一键导出周报的付费意愿。',
      '3. 暂缓通用写作功能，避免与现有产品同质化。',
      formatAttachmentsNote(input),
    ].join('\n');
  }
  if (/标题|文案|发布|品牌|推文/.test(p)) {
    return [
      '### 三版主标题',
      '',
      '**01 · 强调秩序**',
      '> 让纷乱的项目，重新各归其位。',
      '',
      '**02 · 强调掌控感**',
      '> 复杂没有消失，只是终于看得清了。',
      '',
      '**03 · 强调节奏**',
      '> 少一点追问，多一点进展。',
      '',
      '### 建议',
      '- 发布会主视觉选 **01**，与品牌一贯的克制语气最一致。',
      '- 信息流投放选 **03**，更口语，停顿感更强。',
      formatAttachmentsNote(input),
    ].join('\n');
  }
  return [
    '## 结果摘要',
    '',
    `围绕「${truncate(p, 46)}」，我结合 \`${projectNameFromPath(input.projectPath ?? '') || '当前项目'}\` 里的资料整理出以下结论：`,
    '',
    '### 关键发现',
    '- **需求是真实的，但优先级需要收敛**：先解决最影响交付链路的那一个环节，比同时铺开更有效。',
    '- **现有资料支持小步验证**：可以先做一个范围可控的原型或实验，再决定是否扩大投入。',
    '- **主要风险在假设未被验证**：把关键假设写成可证伪的实验，比继续补充方案更有价值。',
    '',
    '### 建议的下一步',
    '1. 明确这次要验证的唯一核心指标，并约定观察周期。',
    '2. 用最小改动完成第一轮验证，记录真实反馈。',
    '3. 根据结果决定继续加码、调整方向或停止。',
    formatAttachmentsNote(input),
  ].join('\n');
}

function writeTaskResult(input: MockTurnInput, decision: PermissionDecision | null): string {
  return writeResult(input, decision);
}

function chatAnswer(input: MockTurnInput): string {
  const p = input.prompt;
  if (/tauri|electron/i.test(p)) {
    return [
      '按桌面 Agent 工作台的场景，**优先推荐 Tauri 2**：',
      '',
      '### 为什么',
      '- **体积与内存更轻**：使用系统 WebView，安装包通常 10–25 MB；Electron 通常 90 MB 起步。',
      '- **本地进程管理很顺**：Rust 侧用 `tokio::process` 管理 ACP 子进程与 JSON-RPC 流，边界清晰。',
      '- **前端体验不打折**：仍然是 React + Vite，组件生态可以完整复用。',
      '',
      '### 需要注意',
      '- macOS / Windows 的 WebView 存在差异，涉及复杂 CSS 时要把兼容性纳入回归。',
      '- 如果团队完全没有 Rust 经验，且强依赖 Chromium 独有行为，Electron 仍是更稳的选择。',
      '',
      '> 一句话：你的诉求（小体积、低内存、本地 CLI 进程）几乎正好落在 Tauri 2 的甜点区。',
      formatAttachmentsNote(input),
    ].join('\n');
  }
  if (/周报|改写|润色/.test(p)) {
    return [
      '**改写版**',
      '',
      '> 本周完成首页改版：与设计对齐 3 轮方案后完成开发并上线；同时修复 2 个线上问题。',
      '',
      '如果希望更强调结果与影响，可以用这一版：',
      '',
      '> 主导首页改版上线（3 轮方案对齐），并清理 2 个线上问题，页面体验与稳定性同步提升。',
      formatAttachmentsNote(input),
    ].join('\n');
  }
  if (/报错|错误|exception|error/i.test(p)) {
    return [
      '这类报错可以先按三步定位：',
      '',
      '1. **确认触发边界**：是稳定复现，还是只在特定输入/环境下出现？',
      '2. **找到第一现场**：看错误栈里第一个属于业务代码的帧，而不是最外层框架包装。',
      '3. **最小化复现**：把输入缩到最小，再对照最近改动定位引入点。',
      '',
      '如果方便，把完整错误栈或相关代码贴进来（也可以作为附件添加），我可以直接帮你判断根因。',
      formatAttachmentsNote(input),
    ].join('\n');
  }
  return [
    `关于「${truncate(p, 40)}」，可以先抓住这三个要点：`,
    '',
    '1. **先定义清楚目标**：你希望最终拿到的是一个判断、一份方案，还是一份可以直接使用的成稿？目标不同，组织方式也不同。',
    '2. **收敛到关键变量**：把影响因素按「影响大小 × 不确定性」排序，优先处理最重要且最不确定的那一项。',
    '3. **给出可执行的下一步**：把结论落到 1–2 个马上能做的动作上，并为它设定一个可观察的结果。',
    '',
    '如果你愿意补充一些背景或约束（比如时间、对象、已有资料），我可以把上面的框架直接应用到你具体的场景里。',
    formatAttachmentsNote(input),
  ].join('\n');
}

function botChatAnswer(input: MockTurnInput): string {
  const p = input.prompt;
  const project = projectNameFromPath(input.projectPath ?? '') || '当前项目';
  if (/假设|最值得|优先验证/.test(p)) {
    return [
      '结合项目里的访谈记录，我认为最值得先验证的是这个假设：',
      '',
      '> **如果 AI 给出的每条结论都能一键回到原始资料，用户会愿意把真实项目放进本地工作区。**',
      '',
      '它同时对应两个最强信号：**对资料锁定的顾虑（7/9）** 与 **对无出处总结的不信任（6/9）**，并且可以用一个两周内的小原型验证。',
      '',
      '**建议的验证方式**：给 5 位受访者一个带引用的结论卡片原型，观察他们是否会在下一次真实写作任务中主动打开来源。',
      formatAttachmentsNote(input),
    ].join('\n');
  }
  if (/结构|目录|项目/.test(p)) {
    return [
      `\`${project}\` 目前是一个典型的「资料 + 产出」双区结构：`,
      '',
      '- `README.md`：项目目标与当前阶段。',
      '- `AGENTS.md`：协作规范与输出偏好。',
      '- `research/`：原始资料、访谈与竞品笔记。',
      '- `drafts/`：正在推进的方案与草稿。',
      '',
      '如果你接下来要查资料或做判断，我会优先从 `research/` 里找依据，再回到 `README.md` 对齐当前目标。',
      formatAttachmentsNote(input),
    ].join('\n');
  }
  if (/值得|需求|判断|要不要/.test(p)) {
    return [
      '我的判断是：**值得做小范围验证，但还不适合直接投入完整开发**。',
      '',
      '### 判断依据',
      '- 这个问题在访谈中被反复提到，说明痛点真实存在。',
      '- 但目前还缺少「用户愿意为它改变现有工作流」的证据。',
      '- 最小验证成本可控，可以先做一个只覆盖核心链路的原型。',
      '',
      '### 我会怎么验证',
      '1. 找 3–5 位目标用户做一次真实任务测试，而不是只听意见。',
      '2. 观察他们是否在没有提示的情况下主动使用。',
      '3. 设定明确的继续/停止标准，再决定下一步。',
      formatAttachmentsNote(input),
    ].join('\n');
  }
  if (/文案|标题|表达|发布/.test(p)) {
    return researchResult(input);
  }
  const roleHint = input.botRole ? `作为${input.botRole}，` : '';
  return [
    `${roleHint}我会先把这个问题放回 \`${project}\` 的上下文里看。`,
    '',
    `- **从项目目标看**：「${truncate(p, 42)}」与当前阶段最相关的部分，是先确认它是否能直接推动下一步决策。`,
    '- **从已有资料看**：可以先翻一遍 `research/` 与 `AGENTS.md`，确认我们过去对类似问题做过哪些判断。',
    '- **从执行角度看**：如果它需要改动文件或产出完整交付物，建议切到 **任务面板** 派发成任务卡片，我会按规范执行并只把结果带回来。',
    '',
    '需要的话，告诉我你更关心「查资料」「做判断」还是「直接产出」，我可以继续展开。',
    formatAttachmentsNote(input),
  ].join('\n');
}

export async function runMockTurn(input: MockTurnInput, hooks: MockTurnHooks): Promise<MockTurnResult> {
  const startedAt = Date.now();
  const meta = input.meta;
  const steps: ToolStep[] = [];
  const plan: PlanEntry[] = [];
  const permissionHistory: PermissionRecord[] = [];
  const decisions: PermissionDecision[] = [];
  const subagents: ChildAgent[] = [];
  const usage: UsageInfo = {
    inputTokens: 2_400 + Math.min(9_000, input.prompt.length * 18),
    outputTokens: 820,
    totalTokens: 3_220,
  };

  const snapshotSubagents = (): ChildAgent[] =>
    subagents.map((child) => ({ ...child, logs: [...(child.logs ?? [])] }));

  const emitSubagents = () => {
    if (subagents.length === 0) return;
    hooks.emit({ target: input.target, type: 'subagents', subagents: snapshotSubagents() });
  };

  const pushChildLog = (child: ChildAgent, line: string) => {
    const logs = child.logs ?? (child.logs = []);
    if (logs[logs.length - 1] === line) return;
    logs.push(line);
    if (logs.length > 60) logs.splice(0, logs.length - 60);
  };

  const updateChild = (
    id: string,
    patch: { status?: ChildAgentStatus; progress?: string | null; message?: string | null; log?: string },
  ) => {
    const child = subagents.find((item) => item.id === id);
    if (!child) return;
    if (patch.status) child.status = patch.status;
    if (patch.progress !== undefined) child.progress = patch.progress;
    if (patch.message !== undefined) child.message = patch.message;
    if (patch.log) pushChildLog(child, patch.log);
    if (patch.status) {
      const label =
        patch.status === 'done' ? '已完成' : patch.status === 'error' ? '出错' : patch.status === 'cancelled' ? '已取消' : '运行中';
      pushChildLog(child, `状态：${label}`);
    }
    child.updatedAt = new Date().toISOString();
    emitSubagents();
  };

  const markRemainingSubagents = (status: ChildAgentStatus) => {
    for (const child of subagents) {
      if (child.status === 'running') {
        child.status = status;
        const label = status === 'done' ? '已完成' : status === 'error' ? '出错' : status === 'cancelled' ? '已取消' : '运行中';
        pushChildLog(child, `状态：${label}`);
        child.updatedAt = new Date().toISOString();
      }
    }
  };

  const upsertStep = (step: ToolStep) => {
    const index = steps.findIndex((s) => s.toolCallId === step.toolCallId);
    const merged = index === -1 ? step : { ...steps[index], ...step };
    if (index === -1) steps.push(merged);
    else steps[index] = merged;
    hooks.emit({ target: input.target, type: 'tool_call', toolCall: { ...merged } });
  };

  const emitPlan = (entries: PlanEntry[]) => {
    plan.splice(0, plan.length, ...entries);
    hooks.emit({ target: input.target, type: 'plan', entries: entries.map((e) => ({ ...e })) });
  };

  const cancelledResult = (): MockTurnResult => {
    markRemainingSubagents('cancelled');
    return {
      text: '',
      reasoning: '',
      steps,
      plan,
      permissionHistory,
      decisions,
      subagents: snapshotSubagents(),
      stopReason: 'cancelled',
      usage: null,
      durationMs: Date.now() - startedAt,
      modelName: modelLabel(meta),
    };
  };

  await hooks.sleep(120);
  if (hooks.isCancelled()) return cancelledResult();

  const greeting = isShortChat(input);
  const write = shouldWrite(input);
  const reasoning = greeting ? '' : buildReasoning(input, write);
  const model = configValue(meta, 'model', 'demo-2.5');
  const fast = model === 'demo-mini' || configValue(meta, 'mode', 'balanced') === 'fast';

  let finalText: string;
  let decision: PermissionDecision | null = null;

  if (greeting) {
    finalText = simpleGreetingReply(input);
    await streamText(finalText, input.target, hooks);
    return {
      text: finalText,
      reasoning: '',
      steps,
      plan,
      permissionHistory,
      decisions,
      subagents: [],
      stopReason: 'end_turn',
      usage: { inputTokens: 180, outputTokens: 64, totalTokens: 244 },
      durationMs: Date.now() - startedAt,
      modelName: modelLabel(meta),
    };
  }

  // ACP agents stream reasoning separately from the visible message.
  if (reasoning) {
    for (const chunk of chunkText(reasoning, 14)) {
      if (hooks.isCancelled()) return cancelledResult();
      hooks.emit({ target: input.target, type: 'thought_delta', text: chunk });
      await hooks.sleep(fast ? 8 : 16);
    }
  }

  if (input.mode === 'task') {
    emitPlan([
      { content: '确认项目规范与目标范围', priority: 'high', status: 'in_progress' },
      { content: write ? '定位需要改动的文件' : '检索项目资料与事实依据', priority: 'high', status: 'pending' },
      { content: write ? '实施改动并自检' : '归纳关键发现与结论', priority: 'medium', status: 'pending' },
      { content: write ? '验证结果并整理交付' : '整理可执行的建议', priority: 'high', status: 'pending' },
    ]);

    // Browser preview simulates child ACP sessions dispatched by the selected agent.
    const nowIso = new Date().toISOString();
    const specs = write
      ? [
          { id: `child_${Date.now().toString(36)}_1`, name: '代码检索', task: '定位相关实现与依赖', progress: '正在读取 AGENTS.md 与目录结构' },
          { id: `child_${Date.now().toString(36)}_2`, name: '实现改动', task: '按规范修改组件与样式', progress: '检查现有页面结构与样式' },
          { id: `child_${Date.now().toString(36)}_3`, name: '构建验证', task: '运行类型检查与构建', progress: '准备验证环境' },
        ]
      : [
          { id: `child_${Date.now().toString(36)}_1`, name: '资料检索', task: '检索项目资料与事实依据', progress: '正在读取 AGENTS.md 与目录结构' },
          { id: `child_${Date.now().toString(36)}_2`, name: '要点归纳', task: '归纳关键发现与结论', progress: '梳理项目资料中的事实依据' },
          { id: `child_${Date.now().toString(36)}_3`, name: '结论复核', task: '检查结论与引用', progress: '准备核对引用来源' },
        ];
    for (const spec of specs) {
      subagents.push({
        id: spec.id,
        name: spec.name,
        task: spec.task,
        status: 'running',
        progress: spec.progress,
        message: null,
        logs: ['已派出子 ACP'],
        startedAt: nowIso,
        updatedAt: nowIso,
      });
    }
    emitSubagents();
  }

  const project = projectNameFromPath(input.projectPath ?? '') || 'project';
  const stepDelay = fast ? 200 : 360;
  const childId = (index: number) => subagents[index]?.id;

  // Step 1 — read project memory
  const tool1 = `demo_${Date.now().toString(36)}_1`;
  upsertStep({
    toolCallId: tool1,
    title: '读取 AGENTS.md 与项目结构',
    kind: 'read',
    status: 'in_progress',
    locations: [{ path: `${project}/AGENTS.md` }],
  });
  await hooks.sleep(stepDelay);
  if (hooks.isCancelled()) return cancelledResult();
  upsertStep({
    toolCallId: tool1,
    title: '读取 AGENTS.md 与项目结构',
    kind: 'read',
    status: 'completed',
    locations: [{ path: `${project}/AGENTS.md` }, { path: `${project}/README.md` }],
    rawOutput: '已确认协作规范与当前项目目标',
  });
  if (subagents.length > 0) {
    const first = childId(0);
    const second = childId(1);
    if (first) {
      updateChild(first, {
        status: 'done',
        progress: write ? '已定位相关实现与依赖' : '已确认项目资料与范围',
        log: '完成：读取项目规范',
      });
    }
    if (second) {
      updateChild(second, {
        progress: write ? '梳理需要改动的组件与样式' : '检索项目资料与访谈记录',
      });
    }
  }

  if (input.mode === 'task') {
    emitPlan([
      { content: '确认项目规范与目标范围', priority: 'high', status: 'completed' },
      { content: write ? '定位需要改动的文件' : '检索项目资料与事实依据', priority: 'high', status: 'in_progress' },
      { content: write ? '实施改动并自检' : '归纳关键发现与结论', priority: 'medium', status: 'pending' },
      { content: write ? '验证结果并整理交付' : '整理可执行的建议', priority: 'high', status: 'pending' },
    ]);
  }

  // Step 2 — search memory
  const tool2 = `demo_${Date.now().toString(36)}_2`;
  upsertStep({
    toolCallId: tool2,
    title: write ? '定位相关实现与依赖' : '检索项目记忆与相关资料',
    kind: 'search',
    status: 'in_progress',
    rawInput: { query: truncate(input.prompt, 32) },
  });
  await hooks.sleep(stepDelay);
  if (hooks.isCancelled()) return cancelledResult();
  upsertStep({
    toolCallId: tool2,
    title: write ? '定位相关实现与依赖' : '检索项目记忆与相关资料',
    kind: 'search',
    status: 'completed',
    rawInput: { query: truncate(input.prompt, 32) },
    rawOutput: write
      ? '找到 2 个相关文件，现有结构与规范一致'
      : '命中 4 条相关记录，其中 2 条来自最近的访谈与竞品笔记',
  });
  if (subagents.length > 1) {
    const second = childId(1);
    if (second) {
      updateChild(second, {
        progress: write ? '正在修改组件与样式' : '归纳关键发现与结论',
      });
    }
  }

  if (write) {
    if (input.mode === 'task') {
      emitPlan([
        { content: '确认项目规范与目标范围', priority: 'high', status: 'completed' },
        { content: '定位需要改动的文件', priority: 'high', status: 'completed' },
        { content: '实施改动并自检', priority: 'medium', status: 'in_progress' },
        { content: '验证结果并整理交付', priority: 'high', status: 'pending' },
      ]);
    }

    const tool3 = `demo_${Date.now().toString(36)}_3`;
    const targetPath = `${project}/src/features/update.tsx`;
    const toolPreview: ToolCallPreview = {
      toolCallId: tool3,
      title: `修改 ${targetPath}`,
      kind: 'edit',
      status: 'pending',
      locations: [{ path: targetPath }],
      rawInput: { path: targetPath, summary: truncate(input.prompt, 80) },
    };
    upsertStep({ ...toolPreview, toolCallId: tool3, title: toolPreview.title ?? '写入文件', status: 'pending' });

    const permissionOptions: PermissionOption[] = [
      { optionId: 'allow_once', name: '允许一次', kind: 'allow_once' },
      { optionId: 'allow_always', name: '本次会话内允许', kind: 'allow_always' },
      { optionId: 'reject_once', name: '拒绝', kind: 'reject_once' },
    ];
    const requestedAt = new Date().toISOString();
    decision = await hooks.requestPermission(toolPreview, permissionOptions);
    decisions.push(decision);
    permissionHistory.push({
      requestId: decision.requestId,
      toolCall: toolPreview,
      options: permissionOptions,
      createdAt: requestedAt,
      decision,
    });

    if (decision.cancelled || hooks.isCancelled()) return cancelledResult();

    const rejected = /reject|deny/i.test(decision.optionId ?? '');
    await hooks.sleep(fast ? 140 : 260);
    if (hooks.isCancelled()) return cancelledResult();
    upsertStep({
      toolCallId: tool3,
      title: toolPreview.title ?? '修改文件',
      status: rejected ? 'failed' : 'completed',
      rawOutput: rejected ? '未获得写入授权，已跳过改动' : '已写入变更并通过局部自检',
    });

    if (!rejected) {
      if (input.mode === 'task') {
        emitPlan([
          { content: '确认项目规范与目标范围', priority: 'high', status: 'completed' },
          { content: '定位需要改动的文件', priority: 'high', status: 'completed' },
          { content: '实施改动并自检', priority: 'medium', status: 'completed' },
          { content: '验证结果并整理交付', priority: 'high', status: 'in_progress' },
        ]);
      }
      const tool4 = `demo_${Date.now().toString(36)}_4`;
      upsertStep({
        toolCallId: tool4,
        title: '运行构建与类型检查',
        kind: 'execute',
        status: 'in_progress',
        rawInput: { command: 'pnpm build' },
      });
      await hooks.sleep(stepDelay + 80);
      if (hooks.isCancelled()) return cancelledResult();
      upsertStep({
        toolCallId: tool4,
        title: '运行构建与类型检查',
        kind: 'execute',
        status: 'completed',
        rawInput: { command: 'pnpm build' },
        rawOutput: 'typecheck ✓  build ✓  0 errors',
      });
    }

    if (input.mode === 'task') {
      emitPlan([
        { content: '确认项目规范与目标范围', priority: 'high', status: 'completed' },
        { content: '定位需要改动的文件', priority: 'high', status: 'completed' },
        { content: '实施改动并自检', priority: 'medium', status: 'completed' },
        {
          content: '验证结果并整理交付',
          priority: 'high',
          status: rejected ? 'pending' : 'completed',
        },
      ]);
    }

    finalText = input.mode === 'task' ? writeTaskResult(input, decision) : writeResult(input, decision);
  } else {
    const tool3 = `demo_${Date.now().toString(36)}_3`;
    upsertStep({
      toolCallId: tool3,
      title: '阅读相关资料并归纳要点',
      kind: 'read',
      status: 'in_progress',
    });
    await hooks.sleep(stepDelay);
    if (hooks.isCancelled()) return cancelledResult();
    upsertStep({
      toolCallId: tool3,
      title: '阅读相关资料并归纳要点',
      kind: 'read',
      status: 'completed',
      rawOutput: '提炼出 3 条与当前目标最相关的结论',
    });

    if (input.mode === 'task') {
      emitPlan([
        { content: '确认项目规范与目标范围', priority: 'high', status: 'completed' },
        { content: '检索项目资料与事实依据', priority: 'high', status: 'completed' },
        { content: '归纳关键发现与结论', priority: 'medium', status: 'in_progress' },
        { content: '整理可执行的建议', priority: 'high', status: 'pending' },
      ]);
      await hooks.sleep(180);
      emitPlan([
        { content: '确认项目规范与目标范围', priority: 'high', status: 'completed' },
        { content: '检索项目资料与事实依据', priority: 'high', status: 'completed' },
        { content: '归纳关键发现与结论', priority: 'medium', status: 'completed' },
        { content: '整理可执行的建议', priority: 'high', status: 'completed' },
      ]);
    }

    if (input.mode === 'task') finalText = researchResult(input);
    else if (input.mode === 'bot_chat') finalText = botChatAnswer(input);
    else finalText = chatAnswer(input);
  }

  if (hooks.isCancelled()) return cancelledResult();
  if (subagents.length > 0) {
    for (const [index, child] of subagents.entries()) {
      if (child.status === 'running') {
        child.status = 'done';
        if (index === 1) {
          child.progress = write ? '已完成改动并通过自检' : '已完成要点归纳';
        } else if (index === 2) {
          child.progress = write ? '类型检查与构建全部通过' : '已核对结论与引用';
        }
        pushChildLog(child, '状态：已完成');
        child.updatedAt = new Date().toISOString();
      }
    }
    emitSubagents();
  }
  await streamText(finalText, input.target, hooks, fast ? 9 : 16);
  if (hooks.isCancelled()) return cancelledResult();

  usage.outputTokens = Math.max(180, Math.round(finalText.length * 0.72));
  usage.totalTokens = (usage.inputTokens ?? 0) + usage.outputTokens;

  return {
    text: finalText,
    reasoning,
    steps,
    plan,
    permissionHistory,
    decisions,
    subagents: snapshotSubagents(),
    stopReason: 'end_turn',
    usage,
    durationMs: Date.now() - startedAt,
    modelName: modelLabel(meta),
  };
}

function chunkText(text: string, size: number): string[] {
  const chunks: string[] = [];
  for (let i = 0; i < text.length; i += size) chunks.push(text.slice(i, i + size));
  return chunks;
}

async function streamText(text: string, target: AcpTarget, hooks: MockTurnHooks, delay = 16): Promise<void> {
  const chunks = chunkText(text, 9);
  for (const chunk of chunks) {
    if (hooks.isCancelled()) return;
    hooks.emit({ target, type: 'message_delta', text: chunk });
    await hooks.sleep(delay);
  }
}
