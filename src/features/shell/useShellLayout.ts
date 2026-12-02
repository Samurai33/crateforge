import { type RefObject, useEffect } from 'react';
import { useUi } from '../../app/store';

/** Docked panel widths and the least room the main view keeps, in rem (they scale with zoom). */
export const SIDEBAR_REM = 14;
export const INSPECTOR_REM = 18.75;
const MAIN_MIN_REM = 40;

/**
 * Which panels have no room to dock (WCAG 1.4.4 / 1.4.10): measured in rem, so zooming in is the
 * same as a narrower window. The inspector gives way first, then the sidebar. The user's own
 * open/closed choice is never touched: a panel that fits again is docked as they left it.
 */
export function useShellLayout(rootRef: RefObject<HTMLElement | null>): void {
  const setNarrow = useUi((s) => s.setNarrow);
  const sidebarOpen = useUi((s) => s.sidebarOpen);
  const inspectorOpen = useUi((s) => s.inspectorOpen);
  const zoom = useUi((s) => s.zoom);

  // biome-ignore lint/correctness/useExhaustiveDependencies: zoom changes the root font size, so the same pixels are fewer rem; the observer can't see that
  useEffect(() => {
    const el = rootRef.current;
    if (el === null) {
      return;
    }
    const measure = () => {
      const rem = Number.parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
      const room = el.clientWidth / rem;
      const inspector = room - (sidebarOpen ? SIDEBAR_REM : 0) - INSPECTOR_REM < MAIN_MIN_REM;
      const inspectorDocked = inspectorOpen && !inspector;
      const sidebar = room - SIDEBAR_REM - (inspectorDocked ? INSPECTOR_REM : 0) < MAIN_MIN_REM;
      setNarrow({ sidebar, inspector });
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, [rootRef, setNarrow, sidebarOpen, inspectorOpen, zoom]);
}
