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
    // A cold Vite (first spec in a fresh WebKit) can take well over the default 5 s to render.
    await expect(guide).toBeVisible({ timeout: 30_000 });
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

/**
 * Presses `key` until `target` holds the focus (arrow keys inside a tree row, a menu or a list).
 * Virtual focus counts too: the palette keeps DOM focus in its search field (aria-activedescendant).
 */
async function arrowTo(page: Page, target: Locator, key: string, max = 12): Promise<void> {
  const reached = async () =>
    (await isFocused(target, false)) ||
    ((await target.count()) > 0 && (await target.first().getAttribute('data-focused')) === 'true');
  for (let i = 0; i < max; i += 1) {
    if (await reached()) {
      return;
    }
    await page.keyboard.press(key);
  }
  expect(await reached(), `${target} reached with ${key}`).toBe(true);
}

/** Keyboard-selects data row `index` alone: into the grid, Home, then arrows (plain arrows select). */
async function selectRow(page: Page, index: number): Promise<void> {
  await tabTo(page, grid(page), { within: true });
  // From the header, ArrowDown enters the rows; Home then selects the first one.
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Home');
  for (let i = 0; i < index; i += 1) {
    await page.keyboard.press('ArrowDown');
  }
  await expect(grid(page).locator('[role="row"][aria-selected="true"]')).toHaveCount(1);
}

/** Text of the data rows (header row excluded) of the main grid, in order. */
async function gridTitles(page: Page): Promise<string[]> {
  return grid(page).evaluate((el) =>
    [...el.querySelectorAll('[role="row"]')].slice(1).map((r) => r.textContent ?? ''),
  );
}

test('keyboard alternatives to every drag (WCAG 2.5.7)', async ({ page }) => {
  const problems: string[] = [];
  page.on('pageerror', (e) => problems.push(`pageerror: ${e.message}`));
  await page.goto('/');
  // A cold Vite (first spec in a fresh WebKit) can take well over the default 5 s to render.
  const guide = page.getByRole('dialog', { name: 'Welcome to CrateForge' });
  await expect(guide).toBeVisible({ timeout: 30_000 });
  await tabTo(page, guide.getByRole('button', { name: /Just a folder/ }));
  await page.keyboard.press('Enter');
  await expect(cellRow(page, 'Zebra Katz')).toBeVisible();

  await test.step('new playlist and folder', async () => {
    for (const [action, name] of [
      ['New playlist', 'Warm-up'],
      ['New playlist folder', 'Sets'],
    ] as const) {
      // "New playlist" also matches "New playlist folder": walk to the exact item.
      await page.keyboard.press('ControlOrMeta+k');
      const palette = page.getByRole('dialog', { name: 'Command palette' });
      await page.keyboard.type(action);
      await arrowTo(page, palette.getByRole('menuitem', { name: action, exact: true }), 'ArrowDown');
      await page.keyboard.press('Enter');
      const dialog = page.getByRole('dialog');
      await tabTo(page, dialog.getByRole('textbox', { name: 'Name' }));
      await page.keyboard.type(name);
      await page.keyboard.press('Enter');
      await expect(dialog).toBeHidden();
      await expect(page.getByRole('row', { name: new RegExp(name) }).first()).toBeVisible();
    }
  });

  await test.step('add tracks to a playlist without dragging them', async () => {
    // Creating a list opens it: back to the whole library.
    await command(page, 'Go to Library');
    for (const title of ['Autobahn', 'Ima Read']) {
      await page.keyboard.press('ControlOrMeta+f');
      await page.keyboard.press('ControlOrMeta+a');
      await page.keyboard.type(title);
      // Every row shown matches (a title may have a duplicate copy); the first one gets added.
      await expect
        .poll(async () => {
          const rows = await gridTitles(page);
          return rows.length > 0 && rows.every((r) => r.includes(title));
        })
        .toBe(true);
      await selectRow(page, 0);
      await command(page, 'Add selection to playlist');
      const dialog = page.getByRole('dialog', { name: /to a playlist/ });
      await expect(dialog).toBeVisible();
      const target = dialog.getByRole('option', { name: 'Warm-up' });
      await tabTo(page, target);
      await page.keyboard.press('Enter');
      await expect(dialog).toBeHidden();
      await expectSensibleFocus(page, `${title} added`);
    }
    await page.keyboard.press('ControlOrMeta+f');
    await page.keyboard.press('ControlOrMeta+a');
    await page.keyboard.press('Delete');
  });

  const warmUp = page.getByRole('row', { name: /Warm-up/ }).first();

  await test.step('reorder playlist entries (Alt+arrows and the palette)', async () => {
    await tabTo(page, page.getByLabel('Find a list'), { back: true, max: 120 });
    await page.keyboard.press('Tab');
    await arrowTo(page, warmUp, 'ArrowDown');
    await page.keyboard.press('Enter');
    await expect.poll(() => gridTitles(page)).toHaveLength(2);
    expect((await gridTitles(page))[0]).toContain('Autobahn');

    await selectRow(page, 1);
    await page.keyboard.press('Alt+ArrowUp');
    await expect.poll(async () => (await gridTitles(page))[0]).toContain('Ima Read');
    await expect(page.getByText('Moved to position 1 of 2.').first()).toBeAttached();

    await command(page, 'Move selection down in playlist');
    await expect.poll(async () => (await gridTitles(page))[0]).toContain('Autobahn');
    await expectSensibleFocus(page, 'entries moved');
  });

  await test.step('move a playlist into a folder from its actions menu', async () => {
    await tabTo(page, page.getByLabel('Find a list'), { back: true, max: 120 });
    await page.keyboard.press('Tab');
    await arrowTo(page, warmUp, 'ArrowDown');
    // The row's buttons (drag handle, actions) are reached with the arrow keys.
    await arrowTo(page, page.getByRole('button', { name: 'Actions for Warm-up' }), 'ArrowRight');
    await page.keyboard.press('Enter');
    await arrowTo(page, page.getByRole('menuitem', { name: 'Move to…' }), 'ArrowDown', 20);
    await page.keyboard.press('Enter');
    const dialog = page.getByRole('dialog', { name: 'Move Warm-up' });
    await expect(dialog).toBeVisible();
    await tabTo(page, dialog.getByRole('listbox'), { within: true });
    await arrowTo(page, dialog.getByRole('option', { name: /Sets/ }), 'ArrowDown');
    await page.keyboard.press('Enter');
    await expect(dialog).toBeHidden();
    await expect(page.getByText('Warm-up moved.').first()).toBeAttached();
    const lists = await page.evaluate(() => window.__E2E__.backend.handle('lists_tree', {}));
    const tree = lists as { name: string; id: number; parent: number | null }[];
    const sets = tree.find((l) => l.name === 'Sets');
    expect(tree.find((l) => l.name === 'Warm-up')?.parent).toBe(sets?.id);
    await expectSensibleFocus(page, 'list moved');
  });

  await test.step('reorder tag categories with Move up / Move down', async () => {
    await command(page, 'Manage tags');
    const dialog = page.getByRole('dialog', { name: /tags/i });
    await expect(dialog).toBeVisible();
    const categories = dialog.getByRole('grid', { name: 'Tag categories' });
    const first = categories.getByRole('row').first();
    await expect(first).toContainText(/Vibe/);
    // Arrows move between categories; Tab walks the fields inside one.
    await tabTo(page, categories.getByRole('row', { name: 'Vibe' }));
    await page.keyboard.press('ArrowDown');
    await expect(categories.getByRole('row', { name: 'Situation' })).toBeFocused();
    await tabTo(page, dialog.getByRole('button', { name: 'Move Situation up' }), { max: 20 });
    await page.keyboard.press('Enter');
    await expect(first.getByRole('textbox').first()).toHaveValue('Situation');
    await expect(page.getByText('Moved Situation to position 1 of 2.').first()).toBeAttached();
    // Focus follows the moved category: its up button is now disabled, so its twin.
    await expect(dialog.getByRole('button', { name: 'Move Situation down' })).toBeFocused();
    // Escape from a button inside a category row still closes the dialog.
    await page.keyboard.press('Escape');
    await expect(dialog).toBeHidden();
    await expectSensibleFocus(page, 'tags dialog closed');
  });

  expect(await page.evaluate(() => [...window.__E2E__.backend.unhandled])).toEqual([]);
  expect(problems).toEqual([]);
});
