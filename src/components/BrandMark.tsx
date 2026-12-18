import { cn } from '../lib/format';

export function BrandMark({ size = 34, className }: { size?: number; className?: string }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 40 40"
      fill="none"
      className={cn('brand-mark', className)}
      aria-hidden="true"
    >
      <rect width="40" height="40" rx="12" fill="#C9F26B" />
      <rect x="0.5" y="0.5" width="39" height="39" rx="11.5" stroke="#101914" strokeOpacity="0.14" />
      <path
        d="M13.4375 28.125V19.0625a6.5625 6.5625 0 0 1 13.125 0V28.125M7.1875 28.125H32.8125"
        stroke="#14201B"
        strokeWidth="2.35"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      <circle cx="20" cy="20.5" r="2.375" fill="#14201B" />
    </svg>
  );
}
