import { createTheme, type MantineColorsTuple } from '@mantine/core';

const moss: MantineColorsTuple = [
  '#f0f7f3',
  '#e1efe8',
  '#c3ddd0',
  '#a2cab8',
  '#83b99f',
  '#6aab8b',
  '#559978',
  '#3e8062',
  '#2f6b52',
  '#1f4a3a',
];

export const theme = createTheme({
  primaryColor: 'moss',
  primaryShade: 8,
  colors: { moss },
  fontFamily:
    "'Manrope Variable', 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', system-ui, sans-serif",
  fontFamilyMonospace: "'SF Mono', 'JetBrains Mono', ui-monospace, Menlo, Consolas, monospace",
  headings: {
    fontFamily:
      "'Manrope Variable', 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', system-ui, sans-serif",
    fontWeight: '750',
  },
  defaultRadius: 'md',
  radius: {
    xs: '6px',
    sm: '9px',
    md: '12px',
    lg: '16px',
    xl: '22px',
  },
  cursorType: 'pointer',
  fontSmoothing: true,
});
