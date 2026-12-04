import { useEffect } from 'react';

const DIALOG = '[role="dialog"], [role="alertdialog"]';

/**
 * A dialog that unmounts can drop the keyboard focus on <body> (react-aria restores focus only when
 * the modal closes in place, not when its parent removes it; dialogs opened from the command palette
 * hit this). A moment after a dialog leaves the DOM with the focus lost, this returns it to the last
 * element focused outside any dialog, or to the main view (WCAG 2.4.3).
 */
export function useFocusRescue(): void {
  useEffect(() => {
    let last: HTMLElement | null = null;
    const onFocusIn = (e: FocusEvent) => {
      if (e.target instanceof HTMLElement && !e.target.closest(DIALOG)) {
        last = e.target;
      }
    };
    let timer: number | undefined;
    const observer = new MutationObserver((mutations) => {
      const dialogGone = mutations.some((m) =>
        [...m.removedNodes].some(
          (n) => n instanceof Element && (n.matches(DIALOG) || n.querySelector(DIALOG) !== null),
        ),
      );
      if (!dialogGone) {
        return;
      }
      window.clearTimeout(timer);
      // Give the modal's own focus restore (and callers that move focus on purpose) time to act.
      timer = window.setTimeout(() => {
        const lost = document.activeElement === document.body || document.activeElement === null;
        if (lost) {
          (last?.isConnected ? last : document.querySelector<HTMLElement>('main'))?.focus({
            preventScroll: true,
          });
        }
      }, 120);
    });
    document.addEventListener('focusin', onFocusIn, true);
    // Modal dialogs are portaled straight under <body>: watching only its children keeps grid
    // scrolling (rows added/removed deep in the tree) out of this callback.
    observer.observe(document.body, { childList: true });
    return () => {
      document.removeEventListener('focusin', onFocusIn, true);
      observer.disconnect();
      window.clearTimeout(timer);
    };
  }, []);
}
