import { test, expect } from '@playwright/test';

test('appearance follows the OS unless overridden and remembers the preference', async ({ page }) => {
  const root = page.locator('html');
  const scheme = (color: 'light' | 'dark') =>
    expect(root).toHaveAttribute('data-mantine-color-scheme', color);

  await page.emulateMedia({ colorScheme: 'dark' });
  await page.goto('/#/settings?tab=appearance');
  await expect(page.getByTestId('appearance-settings')).toBeVisible();
  await expect(page.getByTestId('theme-system')).toHaveAttribute('aria-pressed', 'true');
  await scheme('dark');
  await page.emulateMedia({ colorScheme: 'light' });
  await scheme('light');
  const light = await page.locator('body').evaluate((el) => getComputedStyle(el).backgroundColor);
  await page.getByTestId('theme-dark').click();
  await scheme('dark');
  await expect(page.locator('body')).not.toHaveCSS('background-color', light);
  await page.reload();
  await expect(page.getByTestId('theme-dark')).toHaveAttribute('aria-pressed', 'true');
  await scheme('dark');
  await page.getByTestId('theme-light').click();
  await page.emulateMedia({ colorScheme: 'dark' });
  await scheme('light');
  await page.getByTestId('theme-system').click();
  await scheme('dark');
  await page.getByTestId('new-bot-button').click();
  await expect(page.locator('.mantine-Modal-content')).toHaveCSS('color-scheme', 'dark');
});
