import { expect, test } from '@playwright/test';

test('plans a dive, switches to imperial and prints the slate', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('Within the no-decompression limit, with enough gas.')).toBeVisible();

  await page.getByLabel('Bottom time').fill('90');
  await expect(page.getByText(/past the no-decompression limit/)).toBeVisible();
  await page.getByLabel('Bottom time').fill('35');

  await page.getByRole('link', { name: 'Settings' }).click();
  await page.getByRole('radio', { name: 'Imperial' }).click();
  await page.getByRole('link', { name: 'Plan', exact: true }).click();
  await expect(page.getByRole('spinbutton', { name: 'Depth', exact: true })).toHaveValue('59');
  await expect(page.getByText('No-deco limits on Air')).toBeVisible();

  await page.emulateMedia({ media: 'print' });
  await expect(page.getByRole('heading', { name: 'Slate' })).toBeVisible();
  await expect(page.getByLabel('Dive plan')).toBeHidden();
});

test('validation page shows every same-model limit matching', async ({ page }) => {
  await page.goto('/#validation');
  await expect(page.getByText(/39 of 39 limits match exactly/)).toBeVisible();
  await expect(page.getByRole('img', { name: /No-decompression limit by depth/ })).toBeVisible();
});

test('the page never scrolls sideways', async ({ page }) => {
  for (const hash of ['#plan', '#validation', '#settings']) {
    await page.goto(`/${hash}`);
    const overflow = await page.evaluate(
      () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
    );
    expect(overflow, hash).toBeLessThanOrEqual(0);
  }
});
