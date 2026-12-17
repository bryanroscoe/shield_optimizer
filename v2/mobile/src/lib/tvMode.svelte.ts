// 10-foot Android TV mode state and spatial D-pad navigation controller (#490).
//
// Activates automatically when Android reports `UI_MODE_TYPE_TELEVISION` via
// `tv_runtime_info`, or when explicitly toggled via `?tv=1` (query string) or
// the user preference in More (`atv.tvMode.v1`) for verification/demo runs.
// Leaves the mobile portrait phone layout completely untouched when inactive.

import { api } from "./api";
import { syncTopModalScrollStops, topModalNode } from "./modal";
import type { Screen } from "./router.svelte";
import type { FireOsEvidence, TvRuntimeInfo } from "./types";

export type TvModeOverride = "auto" | "on" | "off";
export type DpadDirection = "up" | "down" | "left" | "right";

export interface FocusRect {
  left: number;
  top: number;
  right: number;
  bottom: number;
  width: number;
  height: number;
}

const STORAGE_KEY = "atv.tvMode.v1";

const FOCUSABLE_SELECTOR = [
  "button:not([disabled]):not([aria-hidden='true'])",
  "a[href]:not([aria-hidden='true'])",
  "input:not([disabled]):not([type='hidden'])",
  "select:not([disabled])",
  "textarea:not([disabled])",
  "summary",
  "[tabindex='0']:not([aria-hidden='true'])",
].join(", ");

/// Parse `?tv=1` / `?tv=0` override from `location.search`.
export function parseTvQueryParam(search: string): "on" | "off" | null {
  try {
    const value = new URLSearchParams(search).get("tv")?.trim().toLowerCase();
    if (value === "1" || value === "true" || value === "on") return "on";
    if (value === "0" || value === "false" || value === "off") return "off";
    return null;
  } catch {
    return null;
  }
}

/// Pure: decide whether 10-foot TV mode is active.
/// Explicit `?tv=` query parameter wins first, then explicit user override,
/// then Android's runtime `UI_MODE_TYPE_TELEVISION` flag.
export function resolveTvModeActive(
  override: TvModeOverride,
  detectedTelevision: boolean,
  queryParam: "on" | "off" | null,
): boolean {
  if (queryParam === "on") return true;
  if (queryParam === "off") return false;
  if (override === "on") return true;
  if (override === "off") return false;
  return detectedTelevision;
}

/// Pure spatial D-pad selector: given the focused element's bounding rect and a
/// list of candidate rects, choose the best next focus target in `direction`.
export function pickDirectionalCandidate<T>(
  current: FocusRect,
  direction: DpadDirection,
  candidates: ReadonlyArray<{ item: T; rect: FocusRect }>,
): T | null {
  const cx = current.left + current.width / 2;
  const cy = current.top + current.height / 2;
  let bestItem: T | null = null;
  let bestScore = Number.POSITIVE_INFINITY;

  for (const candidate of candidates) {
    const r = candidate.rect;
    if (r.width <= 0 || r.height <= 0) continue;
    const tx = r.left + r.width / 2;
    const ty = r.top + r.height / 2;
    const dx = tx - cx;
    const dy = ty - cy;

    let primary = 0;
    let secondary = 0;
    let overlapsCrossAxis = false;

    if (direction === "up") {
      if (dy >= -4) continue;
      primary = -dy;
      secondary = Math.abs(dx);
      overlapsCrossAxis = r.left < current.right && r.right > current.left;
    } else if (direction === "down") {
      if (dy <= 4) continue;
      primary = dy;
      secondary = Math.abs(dx);
      overlapsCrossAxis = r.left < current.right && r.right > current.left;
    } else if (direction === "left") {
      if (dx >= -4) continue;
      primary = -dx;
      secondary = Math.abs(dy);
      overlapsCrossAxis = r.top < current.bottom && r.bottom > current.top;
    } else {
      if (dx <= 4) continue;
      primary = dx;
      secondary = Math.abs(dy);
      overlapsCrossAxis = r.top < current.bottom && r.bottom > current.top;
    }

    // Strongly prefer candidates overlapping along the orthogonal axis so
    // vertical lists and horizontal grids feel predictable on a TV remote.
    const crossWeight = overlapsCrossAxis ? 1.0 : 3.2;
    const score = primary + secondary * crossWeight;
    if (score < bestScore) {
      bestScore = score;
      bestItem = candidate.item;
    }
  }

  return bestItem;
}

function readStoredOverride(): TvModeOverride {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (raw === "on" || raw === "off" || raw === "auto") return raw;
  } catch {
    // Storage unavailable (private/SSR).
  }
  return "auto";
}

function currentQueryParam(): "on" | "off" | null {
  if (typeof window === "undefined") return null;
  return parseTvQueryParam(window.location.search);
}

function isElementVisible(el: HTMLElement): boolean {
  if (el.offsetParent === null && getComputedStyle(el).position !== "fixed") return false;
  const style = getComputedStyle(el);
  if (style.visibility === "hidden" || style.display === "none" || style.pointerEvents === "none") {
    return false;
  }
  const rect = el.getBoundingClientRect();
  return rect.width > 0 && rect.height > 0;
}

function activeFocusScope(): ParentNode {
  if (typeof document === "undefined") return {} as ParentNode;
  const topModal = topModalNode();
  if (topModal && isElementVisible(topModal)) return topModal;
  const dialogs = document.querySelectorAll<HTMLElement>(
    "[role='dialog'], [role='alertdialog'], [role='menu']",
  );
  for (let i = dialogs.length - 1; i >= 0; i--) {
    if (isElementVisible(dialogs[i])) return dialogs[i];
  }
  return document;
}

function visibleFocusables(scope: ParentNode): HTMLElement[] {
  const nodes = scope.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR);
  const out: HTMLElement[] = [];
  for (let i = 0; i < nodes.length; i++) {
    const el = nodes[i];
    if (!el.closest("[inert]") && isElementVisible(el)) out.push(el);
  }
  return out;
}

function canScrollInDirection(el: HTMLElement | null, direction: DpadDirection): boolean {
  if (!el || (direction !== "up" && direction !== "down")) return false;
  const style = getComputedStyle(el);
  if (
    !el.hasAttribute("data-modal-scroll-stop") &&
    !/^(auto|scroll)$/.test(style.overflowY)
  ) {
    return false;
  }
  if (el.scrollHeight <= el.clientHeight + 1) return false;
  if (direction === "down") {
    return el.scrollTop + el.clientHeight < el.scrollHeight - 1;
  }
  return el.scrollTop > 1;
}

function isEditableInput(el: Element | null): boolean {
  if (!el) return false;
  const tag = el.tagName;
  if (tag === "TEXTAREA" || tag === "SELECT") return true;
  if (tag === "INPUT") {
    const type = (el as HTMLInputElement).type.toLowerCase();
    return type !== "button" && type !== "submit" && type !== "checkbox" && type !== "radio";
  }
  return (el as HTMLElement).isContentEditable;
}

class TvModeStore {
  detectedTelevision = $state(false);
  hasLeanback = $state(false);
  fireOsEvidence = $state<FireOsEvidence>("unknown");
  androidSdk = $state<number | null>(null);
  distribution = $state<"play" | "tv-sideload" | "sideload">("sideload");
  selfAdbSupported = $state(true);
  selfAdbHost = $state("127.0.0.1");
  selfAdbDefaultPort = $state(5555);
  selfAdbNote = $state(
    "Connects to local Network Debugging on 127.0.0.1:5555 (no root, no background daemon).",
  );
  loaded = $state(false);
  overrideMode = $state<TvModeOverride>(readStoredOverride());
  queryParam = $state<"on" | "off" | null>(currentQueryParam());

  get active(): boolean {
    return resolveTvModeActive(this.overrideMode, this.detectedTelevision, this.queryParam);
  }

  applyRuntimeInfo(info: TvRuntimeInfo): void {
    this.detectedTelevision = Boolean(info.is_television);
    this.hasLeanback = Boolean(info.has_leanback);
    this.fireOsEvidence = info.fire_os_evidence ?? "unknown";
    this.androidSdk = info.android_sdk ?? null;
    this.distribution = info.distribution ?? "sideload";
    this.selfAdbSupported = info.self_adb_supported !== false;
    this.selfAdbHost = info.self_adb_host || "127.0.0.1";
    this.selfAdbDefaultPort = info.self_adb_default_port || 5555;
    this.selfAdbNote = info.self_adb_note || this.selfAdbNote;
    this.loaded = true;
    this.syncDocumentClass();
  }

  async init(): Promise<void> {
    this.queryParam = currentQueryParam();
    this.syncDocumentClass();
    try {
      const info = await api.tvRuntimeInfo();
      if (info && typeof info === "object") {
        this.applyRuntimeInfo(info);
      } else {
        this.loaded = true;
      }
    } catch {
      this.loaded = true;
    }
  }

  setOverride(mode: TvModeOverride): void {
    this.overrideMode = mode;
    try {
      if (mode === "auto") localStorage.removeItem(STORAGE_KEY);
      else localStorage.setItem(STORAGE_KEY, mode);
    } catch {
      // Ignore storage errors.
    }
    this.syncDocumentClass();
  }

  syncDocumentClass(): void {
    if (typeof document === "undefined") return;
    document.documentElement.classList.toggle("tv-mode", this.active);
    if (this.active) {
      document.documentElement.setAttribute("data-tv-mode", "1");
    } else {
      document.documentElement.removeAttribute("data-tv-mode");
    }
  }

  /// Move focus to the first meaningful interactive element in the current
  /// screen or open dialog so D-pad users never lose focus after navigation.
  focusInitial(preferMain = true): boolean {
    if (!this.active || typeof document === "undefined") return false;
    const scope = activeFocusScope();
    const candidates = visibleFocusables(scope);
    if (candidates.length === 0) return false;
    const target =
      (preferMain
        ? candidates.find(
            (el) =>
              !el.closest(".tv-nav-rail") &&
              !el.classList.contains("dropdown-backdrop") &&
              !el.hasAttribute("data-modal-scroll-stop"),
          )
        : null) ??
      candidates.find((el) => !el.hasAttribute("data-modal-scroll-stop")) ??
      candidates[0];
    if (!target) return false;
    target.focus({ preventScroll: false });
    try {
      target.scrollIntoView({ block: "nearest", inline: "nearest" });
    } catch {
      // Older WebView fallback.
    }
    return true;
  }

  /// Attach spatial keyboard D-pad navigation (`ArrowUp/Down/Left/Right`,
  /// `Escape`/`Backspace` back) while TV mode is active.
  attachDpadNavigation(
    getCurrentScreen: () => Screen,
    onBack: () => void,
  ): () => void {
    if (typeof window === "undefined") return () => {};
    const onKeyDown = (event: KeyboardEvent) => {
      if (!this.active) return;
      // Remote screen already maps arrow keys directly to TV ADB/Remote2 input.
      if (getCurrentScreen() === "remote") return;
      if (event.altKey || event.ctrlKey || event.metaKey) return;

      const activeEl = document.activeElement as HTMLElement | null;
      const inTextInput = isEditableInput(activeEl);

      if (event.key === "Escape" || (event.key === "Backspace" && !inTextInput)) {
        if (inTextInput && activeEl) {
          event.preventDefault();
          activeEl.blur();
          return;
        }
        // Let modals handle their own Escape listener if open; otherwise step back.
        const scope = activeFocusScope();
        if (scope === document) {
          event.preventDefault();
          onBack();
        }
        return;
      }

      const dirMap: Record<string, DpadDirection> = {
        ArrowUp: "up",
        ArrowDown: "down",
        ArrowLeft: "left",
        ArrowRight: "right",
      };
      const direction = dirMap[event.key];
      if (!direction) return;

      // Inside a text field, let Left/Right move the text cursor; Up/Down leave the field.
      if (inTextInput && (direction === "left" || direction === "right")) {
        return;
      }

      syncTopModalScrollStops();
      if (canScrollInDirection(activeEl, direction)) {
        return;
      }

      const scope = activeFocusScope();
      const candidates = visibleFocusables(scope).filter(
        (el) => !el.classList.contains("dropdown-backdrop"),
      );
      if (candidates.length === 0) return;

      event.preventDefault();

      if (!activeEl || activeEl === document.body || !candidates.includes(activeEl)) {
        const first = candidates.find((el) => !el.closest(".tv-nav-rail")) ?? candidates[0];
        first.focus();
        first.scrollIntoView({ block: "nearest", inline: "nearest" });
        return;
      }

      const currentRect = activeEl.getBoundingClientRect();
      const others = candidates
        .filter((el) => el !== activeEl)
        .map((item) => {
          const r = item.getBoundingClientRect();
          return {
            item,
            rect: {
              left: r.left,
              top: r.top,
              right: r.right,
              bottom: r.bottom,
              width: r.width,
              height: r.height,
            },
          };
        });

      const next = pickDirectionalCandidate(
        {
          left: currentRect.left,
          top: currentRect.top,
          right: currentRect.right,
          bottom: currentRect.bottom,
          width: currentRect.width,
          height: currentRect.height,
        },
        direction,
        others,
      );

      if (next) {
        next.focus();
        next.scrollIntoView({ block: "nearest", inline: "nearest" });
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }
}

export const tvMode = new TvModeStore();
