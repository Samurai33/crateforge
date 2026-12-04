import AxeBuilder from '@axe-core/playwright';
import { expect, type Page, test } from '@playwright/test';

/**
 * Release gate step 7 (docs/TESTING.md): axe-core over every screen and dialog reachable from the
 * shell, in each theme (dark, light, and both with prefers-contrast: more). Serious and critical
 * WCAG 2.x A/AA violations fail the run; moderate and minor ones are listed as annotations.
 * The manual VoiceOver / NVDA pass stays a human step.
 */

const TAGS = ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'];

const THEMES = [
  { name: 'dark', scheme: 'dark', contrast: 'no-preference', pref: 'dark' },
  { name: 'light', scheme: 'light', contrast: 'no-preference', pref: 'light' },
  { name: 'high-contrast dark', scheme: 'dark', contrast: 'more', pref: 'dark' },
  { name: 'high-contrast light', scheme: 'light', contrast: 'more', pref: 'light' },
  // 1.4.4 / 1.4.10: the minimum window (1024x640) at 200 % zoom is ~ 720x450 CSS px; motion reduced.
  { name: 'dark at 200 % zoom', scheme: 'dark', contrast: 'no-preference', pref: 'dark', zoom: true },
] as const;

const grid = (page: Page) => page.getByRole('grid').first();

/** Runs the command palette action whose label matches `label` (Mod+K, type, Enter). */
async function command(page: Page, label: string): Promise<void> {
  await page.keyboard.press('ControlOrMeta+k');
  const palette = page.getByRole('dialog', { name: 'Command palette' });
  await expect(palette).toBeVisible();
  await palette.getByRole('searchbox', { name: 'Search commands' }).fill(label);
  await expect(palette.getByRole('menuitem').first()).toBeVisible();
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Enter');
  await expect(palette).toBeHidden();
}

async function goto(page: Page, nav: string | RegExp): Promise<void> {
  await page.getByRole('option', { name: nav }).first().click();
}

for (const theme of THEMES) {
  test(`axe: every screen, ${theme.name} theme`, async ({ page }, testInfo) => {
    test.setTimeout(240_000);
    await page.addInitScript((pref) => {
      try {
        localStorage.setItem('cf.theme', pref);
      } catch {
        // storage unavailable: the OS scheme decides
      }
    }, theme.pref);
    await page.emulateMedia({ colorScheme: theme.scheme, contrast: theme.contrast });
    const zoomed = 'zoom' in theme;
    if (zoomed) {
      await page.setViewportSize({ width: 720, height: 450 });
      await page.emulateMedia({ reducedMotion: 'reduce' });
    }

    const problems: string[] = [];
    page.on('pageerror', (e) => problems.push(`pageerror: ${e.message}`));
    const seen = new Set<string>();

    /** One axe pass on whatever is on screen now. */
    async function audit(screen: string): Promise<void> {
      // Let animations and the live-region debounce settle.
      await page.waitForTimeout(250);
      if (zoomed) {
        // Reflow: the page itself never scrolls sideways (the grid may, inside its own region).
        const overflow = await page.evaluate(
          () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
        );
        expect.soft(overflow, `${screen}: horizontal page overflow at 200 % zoom`).toBeLessThanOrEqual(0);
      }
      const { violations } = await new AxeBuilder({ page }).withTags(TAGS).analyze();
      const blocking = violations.filter((v) => v.impact === 'serious' || v.impact === 'critical');
      for (const v of violations) {
        if (v.impact !== 'serious' && v.impact !== 'critical') {
          const key = `${screen}|${v.id}`;
          if (!seen.has(key)) {
            seen.add(key);
            testInfo.annotations.push({
              type: `axe ${v.impact ?? 'minor'}`,
              description: `${screen}: ${v.id} (${v.nodes.length}) ${v.nodes[0]?.target.join(' ') ?? ''}`,
            });
          }
        }
      }
      expect
        .soft(
          blocking.map((v) => ({
            id: v.id,
            impact: v.impact,
            help: v.help,
            nodes: v.nodes.slice(0, 4).map((n) => ({
              target: n.target.join(' '),
              html: n.html.slice(0, 160),
              why: (n.any[0] ?? n.all[0] ?? n.none[0])?.message,
            })),
          })),
          `axe violations on "${screen}"`,
        )
        .toEqual([]);
    }

    /** In a narrow window the sidebar gives way: open it (it peeks over the main view) first. */
    async function sidebar(): Promise<void> {
      if (zoomed && !(await page.getByRole('button', { name: 'New list' }).isVisible())) {
        await page.getByRole('button', { name: 'Sidebar', exact: true }).click();
        await expect(page.getByRole('button', { name: 'New list' })).toBeVisible();
      }
    }
    async function nav(to: string | RegExp): Promise<void> {
      await sidebar();
      await goto(page, to);
    }

    /** Audits an overlay opened by `open`, then closes it with Escape. */
    async function overlay(screen: string, open: () => Promise<void>): Promise<void> {
      await open();
      await audit(screen);
      await page.keyboard.press('Escape');
      await expect(page.getByRole('dialog'), `${screen} closes on Escape`).toHaveCount(0);
    }

    await page.goto('/');
    const welcome = page.getByRole('dialog', { name: 'Welcome to CrateForge' });
    // A cold Vite (first spec in a fresh WebKit) can take well over the default 5 s to render.
    await expect(welcome).toBeVisible({ timeout: 30_000 });
    await audit('first-run guide');
    await welcome.getByRole('button', { name: /Just a folder/ }).click();
    await expect(grid(page).getByRole('row').filter({ hasText: 'Zebra Katz' })).toBeVisible();

    // Library table, inspector and its tabs.
    await audit('library table');
    await grid(page).getByRole('row').filter({ hasText: 'Ima Read' }).click();
    if (zoomed) {
      // Narrow window: the inspector gives way and peeks over the main view on demand.
      await page.getByRole('button', { name: 'Track details' }).click();
    }
    await expect(page.getByRole('textbox', { name: 'Title' })).toHaveValue('Ima Read');
    await audit('inspector: tags');
    for (const tab of ['File', 'Cues', 'Playlists', 'History', 'Sync']) {
      await page.getByRole('tab', { name: tab }).click();
      await audit(`inspector: ${tab.toLowerCase()}`);
    }
    await page.getByRole('tab', { name: 'Tags' }).click();

    // Library-level dialogs and popups.
    await overlay('command palette', () => page.keyboard.press('ControlOrMeta+k'));
    await overlay('notification center', () => page.getByRole('button', { name: /^Notifications/ }).click());
    await overlay('background tasks tray', () => page.getByRole('button', { name: /task/i }).first().click());
    await overlay('edit selected tracks', () => command(page, 'Edit selected tracks'));
    await overlay('find and replace', () => command(page, 'Find and replace'));
    await overlay('edit recipe', () => command(page, 'Edit recipe'));
    await overlay('manage tags', () => command(page, 'Manage tags'));
    await overlay('save view', () => command(page, 'Save the current view'));
    await overlay('lock fields', () => command(page, 'Lock fields of selection'));
    await overlay('reload tags', () => command(page, 'Reload tags from file'));
    await overlay('tag picker', () => command(page, 'Filter tags on selection'));
    await overlay('remap drive', () => command(page, 'Remap a drive'));
    await overlay('new playlist', () => command(page, 'New playlist'));
    await overlay('new smartlist', () => command(page, 'New smartlist'));
    await overlay('new folder', () => command(page, 'New playlist folder'));
    await overlay('recently deleted lists', () => command(page, 'Recently deleted lists'));
    await overlay('welcome guide (reopened)', () => command(page, 'Show the welcome guide'));

    // Playlist tree with a smartlist, then its actions menu.
    await sidebar();
    await page.getByRole('button', { name: 'New list' }).click();
    await page.getByRole('menuitem', { name: 'New smartlist' }).click();
    const dialog = page.getByRole('dialog', { name: 'New smartlist' });
    await dialog.getByRole('textbox', { name: 'Name' }).fill('House only');
    await dialog.getByRole('button', { name: 'Add rule' }).click();
    await dialog.getByRole('textbox', { name: 'Value' }).fill('House');
    await audit('smartlist editor with a rule');
    await dialog.getByRole('button', { name: 'Save smartlist' }).click();
    await sidebar();
    const item = page.getByRole('row', { name: /House only/ }).first();
    await expect(item).toBeVisible();
    await item.click();
    await audit('smartlist in the library');
    await overlay('playlist actions menu', async () => {
      await sidebar();
      await page.getByRole('button', { name: /Actions for House only/ }).click();
    });

    // Views reachable from the sidebar.
    const heading = page.getByRole('main').getByRole('heading').first();
    await nav(/^Home/);
    await expect(heading).toBeVisible();
    await audit('health home');
    await nav(/^Incoming/);
    await audit('incoming');
    await nav(/^Quick Fixes/);
    await expect(heading).toBeVisible();
    await audit('quick fixes');
    await nav(/^Genres/);
    await expect(heading).toBeVisible();
    await audit('genre cleanup');
    await nav(/^Artists/);
    await expect(heading).toBeVisible();
    await audit('artist cleanup');
    await nav(/^Custom Tags/);
    await expect(heading).toBeVisible();
    await audit('custom tags');
    await nav(/^Find Duplicates/);
    await page.getByRole('button', { name: /^Scan/ }).click();
    await expect(page.getByText(/3 groups|3 duplicate groups/).first()).toBeVisible();
    await audit('duplicates with results');
    await nav(/^Find broken tracks/);
    await expect(heading).toBeVisible();
    await audit('broken tracks');
    await nav(/^Backups/);
    await expect(heading).toBeVisible();
    await audit('backups / time machine');
    await nav(/^Settings/);
    await expect(heading).toBeVisible();
    await audit('settings');

    // Sync page and its dialogs.
    await nav(/^Sync/);
    const rekordbox = page.getByRole('region', { name: 'Rekordbox' });
    await expect(rekordbox).toBeVisible();
    await audit('sync');
    await overlay('sync options dialog', () =>
      rekordbox.getByRole('button', { name: /^Options for/ }).click(),
    );
    await rekordbox.getByRole('button', { name: /^Import/ }).click();
    const imp = page.getByRole('dialog', { name: /Import/ });
    await expect(imp.getByText('rekordbox.xml').first()).toBeVisible();
    await audit('sync import dialog');
    await page.keyboard.press('Escape');
    await rekordbox.getByRole('button', { name: /^Export/ }).click();
    const exp = page.getByRole('dialog', { name: 'Export to Rekordbox' });
    await audit('sync export dialog: setup');
    await exp.getByRole('button', { name: /Choose|Change/ }).click();
    await exp.getByRole('button', { name: /Preview/ }).click();
    await expect(exp.getByRole('button', { name: /^Export/ })).toBeEnabled();
    await audit('sync export dialog: plan');
    await exp.getByRole('button', { name: /^Export/ }).click();
    await expect(exp.getByText(/verified/i).first()).toBeVisible();
    await audit('sync export dialog: result');
    await exp.getByRole('button', { name: 'Close' }).click();

    expect(await page.evaluate(() => [...window.__E2E__.backend.unhandled])).toEqual([]);
    expect(problems).toEqual([]);
  });
}
