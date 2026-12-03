import { expect, type Locator, type Page, test } from '@playwright/test';

/**
 * Release gate step 7 (docs/TESTING.md), keyboard half: the whole smoke flow (import, search, edit,
 * undo, smartlist, find dupes, merge, export) with `page.keyboard` only. There is no `.click()`:
 * a control the keyboard can't reach is a failing test (WCAG 2.1.1). After every step the focus
 * must be on a visible element, never on <body> (2.4.3, 2.4.7).
 */

const grid = (page: Page) => page.getByRole('grid').first();
const cellRow = (page: Page, text: string) => grid(page).getByRole('row').filter({ hasText: text });

/** The focused element exists, is not <body>, and is on screen. */
async function expectSensibleFocus(page: Page, step: string): Promise<void> {
  // Focus restoration after a dialog closes takes a frame or two.
  await expect.poll(() => focusState(page), { message: `focus after "${step}"`, timeout: 2000 }).toBe('ok');
}

async function focusState(page: Page): Promise<string> {
  return page.evaluate(() => {
    const el = document.activeElement;
    if (!el || el === document.body || el === document.documentElement) {
      return 'body';
    }
    const r = el.getBoundingClientRect();
    const onScreen =
      r.width > 0 &&
      r.height > 0 &&
      r.bottom > 0 &&
      r.right > 0 &&
      r.top < innerHeight &&
      r.left < innerWidth;
    const name = el.getAttribute('aria-label') ?? el.textContent?.trim().slice(0, 40) ?? '';
    return onScreen ? 'ok' : `off-screen: <${el.tagName.toLowerCase()}> ${name}`;
  });
}

async function describeFocus(page: Page): Promise<string> {
  return page.evaluate(() => {
    const el = document.activeElement;
    return `${el?.tagName.toLowerCase()}[${el?.getAttribute('aria-label') ?? el?.textContent?.trim().slice(0, 20) ?? ''}]`;
  });
}

/** `within`: a focused descendant counts (a grid keeps the focus on a row or cell inside it). */
async function isFocused(target: Locator, within: boolean): Promise<boolean> {
  if ((await target.count()) === 0) {
    return false;
  }
  return target
    .first()
    .evaluate(
      (el, deep) => el === document.activeElement || (deep && el.contains(document.activeElement)),
      within,
    );
}

/** Presses Tab (or Shift+Tab when `back`) until `target` holds the focus; fails if it is never reached. */
async function tabTo(
  page: Page,
  target: Locator,
  { back = false, max = 70, within = false } = {},
): Promise<void> {
  const visited: string[] = [];
  for (let i = 0; i < max; i += 1) {
    if (await isFocused(target, within)) {
      return;
    }
    await page.keyboard.press(back ? 'Shift+Tab' : 'Tab');
    visited.push(await describeFocus(page));
  }
  throw new Error(
    `keyboard focus never reached ${target} in ${max} presses; visited: ${visited.join(' > ')}`,
  );
}

/** Mod+K, type the action name, Enter. */
async function command(page: Page, label: string): Promise<void> {
  await page.keyboard.press('ControlOrMeta+k');
  const palette = page.getByRole('dialog', { name: 'Command palette' });
  await expect(palette).toBeVisible();
  await page.keyboard.type(label);
  await expect(palette.getByRole('menuitem').first()).toBeVisible();
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Enter');
  await expect(palette).toBeHidden();
}

test('keyboard only: import, search, edit, undo, smartlist, dupes, merge, export', async ({ page }) => {
  const problems: string[] = [];
  page.on('pageerror', (e) => problems.push(`pageerror: ${e.message}`));

  await page.goto('/');

  await test.step('import a folder from the first-run guide', async () => {
    const guide = page.getByRole('dialog', { name: 'Welcome to CrateForge' });
    await expect(guide).toBeVisible();
    await expectSensibleFocus(page, 'guide opens');
    await tabTo(page, guide.getByRole('button', { name: /Just a folder/ }));
    await page.keyboard.press('Enter');
    await expect(cellRow(page, 'Zebra Katz')).toBeVisible();
    await expectSensibleFocus(page, 'import done');
  });

  await test.step('search', async () => {
    await page.keyboard.press('ControlOrMeta+f');
    const search = page.getByRole('combobox', { name: /search/i }).first();
    await expect(search).toBeFocused();
    await page.keyboard.type('zebra');
    await expect(cellRow(page, 'Ima Read')).toBeVisible();
    await expect(cellRow(page, 'Autobahn')).toHaveCount(0);
    await expectSensibleFocus(page, 'search typed');
  });

  await test.step('edit a tag (F2) and undo it', async () => {
    // Leave the search box for the grid with Tab, then move to the one matching row.
    await tabTo(page, grid(page), { within: true });
    await page.keyboard.press('ArrowDown');
    await page.keyboard.press('Space');
    await page.keyboard.press('F2');
    // F2 starts an edit: the focus lands in a Title field (the grid's inline editor or the inspector's).
    const title = page.locator(':focus');
    await expect(title).toHaveValue('Ima Read');
    await page.keyboard.press('ControlOrMeta+a');
    await page.keyboard.type('Ima Read (Edited)');
    await page.keyboard.press('Enter');
    await expect(cellRow(page, 'Ima Read (Edited)')).toBeVisible();
    await expectSensibleFocus(page, 'tag edited');

    // Back to the grid, then the undo shortcut.
    await tabTo(page, grid(page), { back: true, within: true });
    await page.keyboard.press('ControlOrMeta+z');
    await expect(cellRow(page, 'Ima Read (Edited)')).toHaveCount(0);
    await expect(cellRow(page, 'Ima Read')).toBeVisible();
    await expectSensibleFocus(page, 'undo');

    // Clear the search for the rest of the flow.
    await page.keyboard.press('ControlOrMeta+f');
    await page.keyboard.press('ControlOrMeta+a');
    await page.keyboard.press('Delete');
    await expect(cellRow(page, 'Autobahn').first()).toBeVisible();
  });

  await test.step('create a smartlist', async () => {
    await command(page, 'New smartlist');
    const dialog = page.getByRole('dialog', { name: 'New smartlist' });
    await expect(dialog).toBeVisible();
    await tabTo(page, dialog.getByRole('textbox', { name: 'Name' }));
    await page.keyboard.type('House only');
    await tabTo(page, dialog.getByRole('button', { name: 'Add rule' }));
    await page.keyboard.press('Enter');
    await tabTo(page, dialog.getByRole('textbox', { name: 'Value' }));
    await page.keyboard.type('House');
    await tabTo(page, dialog.getByRole('button', { name: 'Save smartlist' }));
    await page.keyboard.press('Enter');
    await expect(dialog).toBeHidden();
    await expectSensibleFocus(page, 'smartlist saved');

    // Open it from the playlist tree.
    const item = page.getByRole('row', { name: /House only/ }).first();
    await expect(item).toBeVisible();
    // The playlist tree is the next tab stop after its search field.
    await tabTo(page, page.getByLabel('Find a list'), { back: true, max: 120 });
    await page.keyboard.press('Tab');
    await expect(item).toBeFocused();
    await page.keyboard.press('Enter');
    await expect(cellRow(page, 'One More Time').first()).toBeVisible();
    await expect(cellRow(page, 'Autobahn')).toHaveCount(0);
    await expectSensibleFocus(page, 'smartlist opened');
  });

  await test.step('find duplicates', async () => {
    await command(page, 'Find duplicates');
    const scan = page.getByRole('button', { name: /^Scan/ });
    await expect(scan).toBeVisible();
    await tabTo(page, scan);
    await page.keyboard.press('Enter');
    await expect(page.getByText(/3 groups|3 duplicate groups/).first()).toBeVisible();
    await expectSensibleFocus(page, 'scan done');
  });

  await test.step('merge', async () => {
    await tabTo(page, page.getByRole('button', { name: 'Mark all' }));
    await page.keyboard.press('Enter');
    await tabTo(page, page.getByRole('button', { name: /^Merge/ }));
    await page.keyboard.press('Enter');
    await expect(page.getByRole('main').getByText(/Duplicates merged and archived/)).toBeVisible();
    await expect(page.getByText('0 groups of duplicates')).toBeVisible();
    await expectSensibleFocus(page, 'merge done');
  });

  await test.step('export Rekordbox XML', async () => {
    await command(page, 'Export to Rekordbox');
    const dialog = page.getByRole('dialog', { name: 'Export to Rekordbox' });
    await expect(dialog).toBeVisible();
    await expectSensibleFocus(page, 'export dialog opens');
    await tabTo(page, dialog.getByRole('button', { name: /Choose|Change/ }));
    await page.keyboard.press('Enter');
    await expect(dialog.getByText('rekordbox.xml').first()).toBeVisible();
    await tabTo(page, dialog.getByRole('button', { name: /Preview/ }));
    await page.keyboard.press('Enter');
    const exportButton = dialog.getByRole('button', { name: /^Export/ });
    await expect(exportButton).toBeEnabled();
    await tabTo(page, exportButton);
    await page.keyboard.press('Enter');
    await expect(dialog.getByText(/verified/i).first()).toBeVisible();
    await expect(dialog.getByText('Daft Punk - One More Time')).toBeVisible();
    await expectSensibleFocus(page, 'export done');
    const exported = await page.evaluate(() => window.__E2E__.backend.exported);
    expect(exported).toEqual({ app: 'rekordbox', tracks: 33, lists: 1 });
    await page.keyboard.press('Escape');
    await expect(dialog).toBeHidden();
    await expectSensibleFocus(page, 'export dialog closed');
  });

  expect(await page.evaluate(() => [...window.__E2E__.backend.unhandled])).toEqual([]);
  expect(problems).toEqual([]);
});
