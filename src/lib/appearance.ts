import {
  localStorageColorSchemeManager,
  useComputedColorScheme,
  useMantineColorScheme,
} from '@mantine/core';

export type AppearanceMode = 'system' | 'light' | 'dark';

// Also read by the first-paint script in index.html.
export const appearanceManager = localStorageColorSchemeManager({ key: 'nookmoor.appearance' });

export function useAppearance() {
  const { colorScheme, setColorScheme } = useMantineColorScheme();
  const resolved = useComputedColorScheme('light', { getInitialValueInEffect: false });
  const mode: AppearanceMode = colorScheme === 'auto' ? 'system' : colorScheme;
  const setMode = (next: AppearanceMode) => setColorScheme(next === 'system' ? 'auto' : next);
  return { mode, setMode, resolved };
}
