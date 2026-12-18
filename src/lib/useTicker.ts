import { useEffect, useState } from 'react';

/** Re-renders on an interval while `active` so elapsed-time labels stay fresh. */
export function useTicker(active: boolean, intervalMs = 1000): number {
  const [tick, setTick] = useState(() => Date.now());
  useEffect(() => {
    if (!active) return;
    setTick(Date.now());
    const id = window.setInterval(() => setTick(Date.now()), intervalMs);
    return () => window.clearInterval(id);
  }, [active, intervalMs]);
  return tick;
}
