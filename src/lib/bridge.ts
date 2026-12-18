import type { Bridge } from './bridgeTypes';
import { getMockEngine } from './mock/engine';
import { TauriBridge } from './tauriBridge';

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

let bridgeSingleton: Bridge | null = null;

export function getBridge(): Bridge {
  if (!bridgeSingleton) {
    bridgeSingleton = isTauriRuntime() ? new TauriBridge() : getMockEngine();
  }
  return bridgeSingleton;
}

export const bridge: Bridge = getBridge();

export type { Bridge, CreateTaskInput } from './bridgeTypes';
