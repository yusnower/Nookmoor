import { useState, type ReactNode } from 'react';
import {
  IconAlertTriangle,
  IconBrain,
  IconChevronDown,
  IconCircle,
  IconCircleCheck,
  IconCircleX,
  IconFileCode,
  IconFileText,
  IconGlobe,
  IconLoader2,
  IconPencil,
  IconRoute,
  IconSearch,
  IconShieldCheck,
  IconShieldX,
  IconTerminal2,
  IconTool,
  IconTrash,
} from '@tabler/icons-react';
import type { PermissionRecord, ToolStep } from '../../types';
import { cn, truncate } from '../../lib/format';
import { resolveLocalPath } from '../../lib/links';
import { openLinkTarget } from '../../lib/openTarget';

/* --------------------------------- helpers -------------------------------- */

export function toolKindVisual(kind?: string | null): { icon: ReactNode; label: string } {
  switch (kind) {
    case 'read':
      return { icon: <IconFileText size={15} />, label: '读取' };
    case 'edit':
      return { icon: <IconPencil size={15} />, label: '编辑' };
    case 'delete':
      return { icon: <IconTrash size={15} />, label: '删除' };
    case 'move':
      return { icon: <IconFileCode size={15} />, label: '移动' };
    case 'search':
      return { icon: <IconSearch size={15} />, label: '检索' };
    case 'execute':
      return { icon: <IconTerminal2 size={15} />, label: '执行' };
    case 'think':
      return { icon: <IconBrain size={15} />, label: '思考' };
    case 'fetch':
      return { icon: <IconGlobe size={15} />, label: '获取' };
    default:
      return { icon: <IconTool size={15} />, label: '工具' };
  }
}

export function summarizeValue(value: unknown, max = 150): string {
  if (value == null) return '';
  if (typeof value === 'string') return truncate(value, max);
  if (typeof value === 'number' || typeof value === 'boolean') return String(value);
  if (typeof value === 'object') {
    const obj = value as Record<string, unknown>;
    for (const key of ['command', 'cmd', 'summary', 'message', 'text', 'output', 'stdout', 'query', 'path']) {
      if (typeof obj[key] === 'string') return truncate(obj[key] as string, max);
    }
    try {
      return truncate(JSON.stringify(value), max);
    } catch {
      return '';
    }
  }
  return '';
}

export function commandSummary(raw: unknown): string | null {
  if (raw == null) return null;
  if (typeof raw === 'string') return raw.trim() || null;
  if (typeof raw === 'object') {
    const obj = raw as Record<string, unknown>;
    const cmd = obj.command ?? obj.cmd;
    if (typeof cmd === 'string') {
      const args = Array.isArray(obj.args) ? obj.args.map(String).join(' ') : '';
      return args ? `${cmd} ${args}` : cmd;
    }
    if (Array.isArray(cmd)) return cmd.map(String).join(' ');
    const path = obj.path ?? obj.file;
    if (typeof path === 'string') return path;
  }
  return null;
}

function StepStatusMark({ status }: { status: ToolStep['status'] }) {
  if (status === 'completed') return <IconCircleCheck size={15} className="step-status completed" />;
  if (status === 'failed') return <IconCircleX size={15} className="step-status failed" />;
  if (status === 'in_progress') return <IconLoader2 size={15} className="step-status running spin" />;
  return <IconCircle size={13} className="step-status pending" />;
}

/* -------------------------------- components ------------------------------- */

export function StepRow({
  step,
  dense = false,
  basePath,
}: {
  step: ToolStep;
  dense?: boolean;
  basePath?: string | null;
}) {
  const visual = toolKindVisual(step.kind);
  const out = summarizeValue(step.rawOutput, 160);
  const input = commandSummary(step.rawInput);
  const locations = step.locations ?? [];
  return (
    <div className={cn('step-row', `is-${step.status}`, dense && 'dense')}>
      <span className="step-kind-icon" title={visual.label}>
        {visual.icon}
      </span>
      <div className="step-main">
        <div className="step-title-line">
          <span className="step-title">{step.title || visual.label}</span>
          <StepStatusMark status={step.status} />
        </div>
        {locations.length ? (
          <div className="step-locs">
            {locations.slice(0, 2).map((loc, i) => (
              <button
                key={`${loc.path}-${i}`}
                type="button"
                className="step-loc step-loc-link"
                title={`打开文件：${resolveLocalPath(loc.path, basePath)}`}
                onClick={(event) => {
                  event.stopPropagation();
                  void openLinkTarget({ kind: 'path', path: resolveLocalPath(loc.path, basePath) });
                }}
              >
                {truncate(loc.path, 52)}
              </button>
            ))}
            {locations.length > 2 ? <span className="step-loc-more">+{locations.length - 2}</span> : null}
          </div>
        ) : null}
        {out ? (
          <div className="step-out">{out}</div>
        ) : step.kind === 'execute' && input ? (
          <div className="step-out mono">$ {input}</div>
        ) : null}
      </div>
    </div>
  );
}

export function permissionDecisionLabel(record: PermissionRecord): {
  label: string;
  tone: 'allow' | 'reject' | 'cancel' | 'pending';
} {
  if (!record.decision) return { label: '等待确认', tone: 'pending' };
  if (record.decision.cancelled) return { label: '已取消', tone: 'cancel' };
  const option = record.options.find((o) => o.optionId === record.decision?.optionId);
  const kind = option?.kind ?? '';
  if (kind.startsWith('reject')) {
    return { label: `已拒绝 · ${record.decision.optionName ?? option?.name ?? ''}`.trim(), tone: 'reject' };
  }
  return { label: `已允许 · ${record.decision.optionName ?? option?.name ?? ''}`.trim(), tone: 'allow' };
}

export function PermissionDecisionRow({ record }: { record: PermissionRecord }) {
  const info = permissionDecisionLabel(record);
  const icon =
    info.tone === 'allow' ? (
      <IconShieldCheck size={15} />
    ) : info.tone === 'pending' ? (
      <IconCircle size={14} />
    ) : (
      <IconShieldX size={15} />
    );
  return (
    <div className="perm-record">
      <span className={cn('perm-record-icon', info.tone)}>{icon}</span>
      <div className="perm-record-copy">
        <div className="perm-record-title">{record.toolCall.title || '敏感操作'}</div>
        {record.toolCall.locations?.length ? (
          <div className="perm-record-loc truncate">{record.toolCall.locations[0].path}</div>
        ) : null}
      </div>
      <span className={cn('perm-record-decision', info.tone)}>{info.label}</span>
    </div>
  );
}

export interface ActivityCollapseProps {
  steps?: ToolStep[];
  reasoning?: string;
  permissionHistory?: PermissionRecord[];
  running?: boolean;
  defaultOpen?: boolean;
  emptyLabel?: string;
  hideWhenEmpty?: boolean;
  basePath?: string | null;
}

export function ActivityCollapse({
  steps = [],
  reasoning = '',
  permissionHistory = [],
  running = false,
  defaultOpen = false,
  hideWhenEmpty = true,
  basePath,
}: ActivityCollapseProps) {
  const [open, setOpen] = useState(defaultOpen);
  const hasDetails = steps.length > 0 || !!reasoning || permissionHistory.length > 0;
  if (!running && !hasDetails && hideWhenEmpty) return null;
  if (!running && !hasDetails) return null;

  const activeStep = [...steps].reverse().find((s) => s.status === 'in_progress' || s.status === 'pending');
  const lastStep = steps[steps.length - 1];
  const currentTitle = activeStep?.title || lastStep?.title;
  const parts: string[] = [];
  if (!running) {
    parts.push(steps.length > 0 ? `${steps.length} 步` : '执行详情');
    if (reasoning) parts.push('思考');
    if (permissionHistory.length > 0) parts.push(`${permissionHistory.length} 次授权`);
  }

  return (
    <div className={cn('activity', running && 'is-running', open && 'is-open')}>
      <button
        type="button"
        className="activity-summary"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
      >
        {running ? (
          <>
            <span className="activity-bars" aria-hidden="true">
              <i />
              <i />
              <i />
            </span>
            <span className="activity-summary-text">
              {currentTitle ? (
                <>
                  正在执行 <span className="activity-current">· {truncate(currentTitle, 42)}</span>
                </>
              ) : (
                '正在思考'
              )}
            </span>
            {steps.length > 0 ? <span className="activity-count">{steps.length} 步</span> : null}
          </>
        ) : (
          <>
            <IconRoute size={15} className="activity-route-icon" />
            <span className="activity-summary-text">执行过程</span>
            <span className="activity-count">{parts.join(' · ')}</span>
          </>
        )}
        <IconChevronDown size={15} className="activity-chevron" />
      </button>

      {open ? (
        <div className="activity-body fade-in">
          {reasoning ? (
            <div className="activity-block">
              <div className="activity-block-label">
                <IconBrain size={13} /> 思考过程
              </div>
              <div className="activity-reasoning">{reasoning}</div>
            </div>
          ) : null}

          {steps.length > 0 ? (
            <div className="activity-block">
              <div className="activity-block-label">步骤</div>
              <div className="activity-steps">
                {steps.map((step) => (
                  <StepRow key={step.toolCallId} step={step} dense basePath={basePath} />
                ))}
              </div>
            </div>
          ) : null}

          {permissionHistory.length > 0 ? (
            <div className="activity-block">
              <div className="activity-block-label">权限</div>
              <div className="activity-perms">
                {permissionHistory.map((record) => (
                  <PermissionDecisionRow key={record.requestId} record={record} />
                ))}
              </div>
            </div>
          ) : null}

          {!reasoning && !steps.length && !permissionHistory.length ? (
            <div className="activity-empty">
              <IconAlertTriangle size={14} /> 暂无更多执行细节
            </div>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}


