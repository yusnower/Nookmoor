import type { CSSProperties } from 'react';
import { accent } from '../lib/accents';
import { cn } from '../lib/format';
import type { AccentKey } from '../types';

interface BotAvatarProps {
  avatar: string;
  accentKey?: AccentKey | string | null;
  size?: number;
  radius?: number;
  activity?: 'running' | 'approval' | null;
  className?: string;
}

export function BotAvatar({
  avatar,
  accentKey,
  size = 36,
  radius,
  activity = null,
  className,
}: BotAvatarProps) {
  const a = accent(accentKey);
  const style: CSSProperties = {
    width: size,
    height: size,
    borderRadius: radius ?? Math.round(size * 0.32),
    background: a.bg,
    color: a.fg,
    fontSize: Math.round(size * 0.5),
  };
  return (
    <span className={cn('bot-avatar', className)} style={style} aria-hidden="true">
      <span className="bot-avatar-emoji">{avatar}</span>
      {activity ? <span className={cn('bot-avatar-activity', activity)} /> : null}
    </span>
  );
}
