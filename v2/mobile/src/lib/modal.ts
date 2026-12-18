// One document lock shared by nested sheets/dialogs. Each action owns only its
// own stack entry, so removing an underlying sheet cannot unlock a child modal.
type Options = { onClose: () => void };
type Entry = { node: HTMLElement; options: Options; returnFocus: HTMLElement | null; lastFocus: HTMLElement | null };
const stack: Entry[] = [];
let unlock: (() => void) | undefined;
let documentReturnFocus: HTMLElement | null = null;
let revision = 0;
// The router listens so the Android Back button closes the top modal before
// it pops a screen (lib/router.svelte.ts).
let stackListener: (() => void) | null = null;
export function onModalStackChange(listener: (() => void) | null) { stackListener = listener; }
export function hasOpenModal(): boolean { return stack.length > 0; }
export function topModalNode(): HTMLElement | null {
  const top = stack.at(-1);
  return top?.node.isConnected ? top.node : null;
}
export function syncTopModalScrollStops(): void {
  const top = stack.at(-1);
  if (top?.node.isConnected) syncScrollStops(top.node);
}
/// Back on the top modal, exactly as Escape: its own onClose decides whether
/// it may close right now.
export function closeTopModal(): boolean {
  const top = stack.at(-1);
  if (!top) return false;
  top.options.onClose();
  return true;
}
const focusable = 'button:not(:disabled), a[href], input:not(:disabled), textarea:not(:disabled), select:not(:disabled), [tabindex]:not([tabindex="-1"])';

function controls(node: HTMLElement): HTMLElement[] {
  return Array.from(node.querySelectorAll<HTMLElement>(focusable))
    .filter((element) => element.getClientRects().length > 0 && !element.closest('[inert]'));
}
// The trap cycles controls only, so a scroll area with nothing focusable in it
// (a long confirm's message) could not be scrolled from the keyboard. While
// one actually overflows it becomes a named Tab stop; once it fits, it goes
// back to how the screen wrote it. The attribute lists what was added.
const SCROLL_STOP = 'data-modal-scroll-stop';
function dialogName(element: HTMLElement): string {
  const dialog = element.closest<HTMLElement>('[role="dialog"], [role="alertdialog"]');
  const labelledBy = dialog?.getAttribute('aria-labelledby');
  const label = dialog?.getAttribute('aria-label')
    ?? (labelledBy ? labelledBy.split(/\s+/).map((id) => document.getElementById(id)?.textContent ?? '').join(' ') : '');
  return label?.trim() || 'Scrollable content';
}
function syncScrollStops(node: HTMLElement) {
  for (const element of node.querySelectorAll<HTMLElement>('*')) {
    const added = element.getAttribute(SCROLL_STOP);
    if (added === null && element.hasAttribute('tabindex')) continue;
    const needed = /^(auto|scroll)$/.test(getComputedStyle(element).overflowY)
      && element.scrollHeight > element.clientHeight + 1
      && !element.closest('[inert]')
      && controls(element).length === 0;
    if (needed && added === null) {
      const marks = ['tabindex'];
      element.tabIndex = 0;
      if (!element.hasAttribute('role')) { element.setAttribute('role', 'region'); marks.push('role'); }
      if (!element.hasAttribute('aria-label') && !element.hasAttribute('aria-labelledby')) {
        element.setAttribute('aria-label', dialogName(element));
        marks.push('aria-label');
      }
      element.setAttribute(SCROLL_STOP, marks.join(' '));
    } else if (!needed && added !== null) {
      for (const attribute of added.split(' ')) if (attribute) element.removeAttribute(attribute);
      element.removeAttribute(SCROLL_STOP);
    }
  }
}
function focusControl(element: HTMLElement, entry: Entry) {
  element.focus({ preventScroll: true });
  // Keep the document lock intact while revealing focus inside a long sheet.
  // Walking only modal ancestors avoids scrollIntoView moving the page behind
  // the overlay (and works without newer WebView container:"nearest" support).
  for (let parent = element.parentElement; parent && entry.node.contains(parent); parent = parent.parentElement) {
    if (!/^(auto|scroll)$/.test(getComputedStyle(parent).overflowY) || parent.scrollHeight <= parent.clientHeight) continue;
    const target = element.getBoundingClientRect();
    const bounds = parent.getBoundingClientRect();
    const top = bounds.top + parent.clientTop;
    const bottom = top + parent.clientHeight;
    if (target.top < top) parent.scrollTop += target.top - top;
    else if (target.bottom > bottom) parent.scrollTop += target.bottom - bottom;
  }
}
function focusInside(entry: Entry) {
  // Scroll stops join the Tab cycle but never take initial focus from the
  // first real control (Cancel, on a confirm).
  syncScrollStops(entry.node);
  const items = controls(entry.node);
  const first = items.find((element) => !element.hasAttribute(SCROLL_STOP)) ?? items[0];
  focusControl(first ?? entry.node.querySelector<HTMLElement>('[role="dialog"], [role="alertdialog"], [role="menu"]') ?? entry.node, entry);
}
function holdDocument() {
  const x = window.scrollX;
  const y = window.scrollY;
  const saved: Array<() => void> = [];
  const set = (element: HTMLElement, property: string, value: string) => {
    const before = element.style.getPropertyValue(property);
    const priority = element.style.getPropertyPriority(property);
    saved.push(() => {
      if (before) element.style.setProperty(property, before, priority);
      else element.style.removeProperty(property);
    });
    element.style.setProperty(property, value);
  };
  // A fixed body also covers mobile WebViews where overflow:hidden alone does
  // not stop touch scrolling. Do not disable touch or pinch zoom globally.
  set(document.documentElement, 'overflow', 'hidden');
  set(document.documentElement, 'overscroll-behavior', 'none');
  set(document.body, 'position', 'fixed');
  set(document.body, 'top', `${-y}px`);
  set(document.body, 'left', `${-x}px`);
  set(document.body, 'width', '100%');
  set(document.body, 'overflow', 'hidden');
  return () => {
    saved.reverse().forEach((restore) => restore());
    window.scrollTo({ left: x, top: y, behavior: 'instant' });
  };
}

export function modal(node: HTMLElement, options: Options) {
  const previous = stack.at(-1);
  const active = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  // A triggering action may briefly disable its button while awaiting a safety
  // read, causing the browser to drop focus before its confirmation mounts.
  let returnFocus = active;
  if (!previous && unlock) returnFocus = documentReturnFocus;
  else if (previous && (!active || !previous.node.contains(active))) returnFocus = previous.lastFocus;
  const entry: Entry = { node, options, returnFocus, lastFocus: null };
  if (!stack.length && !unlock) {
    documentReturnFocus = entry.returnFocus;
    unlock = holdDocument();
  }
  stack.push(entry);
  revision++;
  stackListener?.();
  window.dispatchEvent(new Event("atv-modal-change"));
  const initialFocus = requestAnimationFrame(() => {
    if (stack.at(-1) === entry && node.isConnected) focusInside(entry);
  });
  const keydown = (event: KeyboardEvent) => {
    if (stack.at(-1) !== entry) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopImmediatePropagation();
      entry.options.onClose();
    } else if (event.key === 'Tab') {
      syncScrollStops(node);
      const items = controls(node);
      const first = items[0];
      const last = items.at(-1);
      if (!first) {
        event.preventDefault();
        focusInside(entry);
      } else if (event.shiftKey && (document.activeElement === first || !node.contains(document.activeElement))) {
        event.preventDefault();
        if (last) focusControl(last, entry);
      } else if (!event.shiftKey && (document.activeElement === last || !node.contains(document.activeElement))) {
        event.preventDefault();
        focusControl(first, entry);
      }
    }
  };
  const focusin = (event: FocusEvent) => {
    if (stack.at(-1) === entry && event.target instanceof HTMLElement && node.contains(event.target)) entry.lastFocus = event.target;
  };
  document.addEventListener('focusin', focusin);
  document.addEventListener('keydown', keydown, true);
  return {
    update(next: Options) { entry.options = next; },
    destroy() {
      cancelAnimationFrame(initialFocus);
      document.removeEventListener('keydown', keydown, true);
      document.removeEventListener('focusin', focusin);
      const wasTop = stack.at(-1) === entry;
      const index = stack.indexOf(entry);
      if (index < 0) return;
      stack.splice(index, 1);
      const closedAt = ++revision;
      // Svelte can destroy a menu before mounting its replacement in the same
      // update. Retain the document lock/opener until that update settles.
      queueMicrotask(() => {
        if (closedAt !== revision) return;
        stackListener?.();
        window.dispatchEvent(new Event("atv-modal-change"));
        const top = stack.at(-1);
        const fallbackFocus = documentReturnFocus;
        if (!top) {
          documentReturnFocus = null;
          unlock?.();
          unlock = undefined;
        }
        if (!wasTop) {
          // An ancestor removal can supersede a just-closed child's cleanup.
          // Repair focus only if it fell outside the surviving top modal.
          if (top?.node.isConnected && !top.node.contains(document.activeElement)) {
            if (top.lastFocus && controls(top.node).includes(top.lastFocus)) focusControl(top.lastFocus, top);
            else focusInside(top);
          }
          return;
        }
        if (entry.returnFocus?.isConnected && (!top || top.node.contains(entry.returnFocus))) {
          if (top) focusControl(entry.returnFocus, top);
          else entry.returnFocus.focus({ preventScroll: true });
        } else if (top && top.node.isConnected) focusInside(top);
        else if (!top && fallbackFocus?.isConnected) fallbackFocus.focus({ preventScroll: true });
      });
    },
  };
}
