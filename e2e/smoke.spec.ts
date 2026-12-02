import { expect, type Page, test } from '@playwright/test';

/**
 * Release gate step 5 (docs/TESTING.md): import folder -> search -> edit tag -> undo -> create
 * smartlist -> find dupes -> merge -> export Rekordbox XML. The real UI runs in Chromium over the
 * fake backend in e2e/mock (native pickers are mocked at the command level).
 */

const grid = (page: Page) => page.getByRole('grid').first();
const cellRow = (page: Page, text: string) => grid(page).getByRole('row').filter({ hasText: text });

async function unhandled(page: Page): Promise<string[]> {
  return page.evaluate(() => [...window.__E2E__.backend.unhandled]);
}

test('release-gate smoke: import, search, edit, undo, smartlist, dupes, merge, export', async ({ page }) => {
  const problems: string[] = [];
  page.on('pageerror', (e) => problems.push(`pageerror: ${e.message}`));
  page.on('console', (m) => {
    if (m.type() === 'error') {
      problems.push(`console.error: ${m.text()}`);
    }
  });

  await page.goto('/');

  await test.step('import folder (first-run guide -> Just a folder)', async () => {
    await page
      .getByRole('dialog', { name: 'Welcome to CrateForge' })
      .getByRole('button', { name: /Just a folder/ })
      .click();
    await expect(cellRow(page, 'Zebra Katz')).toBeVisible();
    await expect(page.getByText('36 tracks', { exact: false }).first()).toBeVisible();
  });

  await test.step('search', async () => {
    const search = page
      .getByRole('combobox', { name: /search/i })
      .or(page.getByRole('searchbox'))
      .first();
    await search.fill('zebra');
    await expect(cellRow(page, 'Ima Read')).toBeVisible();
    await expect(cellRow(page, 'Autobahn')).toHaveCount(0);
    await search.fill('');
    await expect(cellRow(page, 'Autobahn').first()).toBeVisible();
  });

  await test.step('edit a tag and undo it', async () => {
    await cellRow(page, 'Ima Read').click();
    const title = page.getByRole('textbox', { name: 'Title' });
    await expect(title).toHaveValue('Ima Read');
    await title.fill('Ima Read (Edited)');
    await title.press('Enter');
    await expect(cellRow(page, 'Ima Read (Edited)')).toBeVisible();

    // Focus back on the grid, then the undo shortcut (Ctrl/Cmd+Z).
    await cellRow(page, 'Ima Read (Edited)').click();
    await page.keyboard.press('ControlOrMeta+z');
    await expect(cellRow(page, 'Ima Read (Edited)')).toHaveCount(0);
    await expect(cellRow(page, 'Ima Read')).toBeVisible();
  });

  await test.step('create a smartlist', async () => {
    await page.getByRole('button', { name: 'New list' }).click();
    await page.getByRole('menuitem', { name: 'New smartlist' }).click();
    const dialog = page.getByRole('dialog', { name: 'New smartlist' });
    await dialog.getByRole('textbox', { name: 'Name' }).fill('House only');
    await dialog.getByRole('button', { name: 'Add rule' }).click();
    await dialog.getByRole('textbox', { name: 'Value' }).fill('House');
    await dialog.getByRole('button', { name: 'Save smartlist' }).click();
    const item = page
      .getByRole('row', { name: /House only/ })
      .or(page.getByRole('treeitem', { name: /House only/ }));
    await expect(item.first()).toBeVisible();
    await item.first().click();
    await expect(cellRow(page, 'One More Time').first()).toBeVisible();
    await expect(cellRow(page, 'Autobahn')).toHaveCount(0);
  });

  await test.step('find duplicates', async () => {
    await page
      .getByRole('option', { name: /Find Duplicates/ })
      .or(page.getByRole('button', { name: /Find Duplicates/ }))
      .first()
      .click();
    await page.getByRole('button', { name: /^Scan/ }).click();
    await expect(page.getByText(/3 groups|3 duplicate groups/).first()).toBeVisible();
  });

  await test.step('merge', async () => {
    await page.getByRole('button', { name: 'Mark all' }).click();
    await page.getByRole('button', { name: /^Merge/ }).click();
    await expect(page.getByRole('main').getByText(/Duplicates merged and archived/)).toBeVisible();
    await expect(page.getByText('0 groups of duplicates')).toBeVisible();
  });

  await test.step('export Rekordbox XML', async () => {
    await page
      .getByRole('option', { name: /^Sync/ })
      .or(page.getByRole('button', { name: /^Sync/ }))
      .first()
      .click();
    await page
      .getByRole('region', { name: 'Rekordbox' })
      .getByRole('button', { name: /^Export/ })
      .click();
    const dialog = page.getByRole('dialog', { name: 'Export to Rekordbox' });
    await dialog.getByRole('button', { name: /Choose|Change/ }).click();
    await expect(dialog.getByText('rekordbox.xml').first()).toBeVisible();
    await dialog.getByRole('button', { name: /Preview/ }).click();
    await dialog.getByRole('button', { name: /^Export/ }).click();
    await expect(dialog.getByText(/verified/i).first()).toBeVisible();
    // DD-09: the tracks the merge archived are listed as "remove in rekordbox".
    await expect(dialog.getByText('Daft Punk - One More Time')).toBeVisible();
    const exported = await page.evaluate(() => window.__E2E__.backend.exported);
    expect(exported).toEqual({ app: 'rekordbox', tracks: 33, lists: 1 });
    await dialog.getByRole('button', { name: 'Close' }).click();
  });

  expect(await unhandled(page)).toEqual([]);
  expect(problems).toEqual([]);
});
