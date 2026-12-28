// What the root layout lends to its pages: the update flow and the dialogs it
// owns. Settings drives the same flow as the header badge rather than a copy
// of it, so there is one download, one restart prompt and one set of notes.
import { getContext, setContext } from "svelte";
import type { UpdateChannel } from "./types";

export interface AppShell {
  readonly currentVersion: string | null;
  /// The version the updater would install, or "" when there is none.
  readonly pendingVersion: string;
  readonly updateBusy: boolean;
  readonly updateInstalled: boolean;
  readonly updateProgress: string;
  readonly restartFailed: boolean;
  /// A published tag the updater manifest has not caught up with yet.
  readonly rollingOutVersion: string | null;
  /// Who installs updates for this copy. Anything but "self" means something
  /// outside the app delivers them; the in-app updater and its switch are off.
  readonly updateChannel: UpdateChannel;
  readonly checking: boolean;
  /// The outcome of the last check started from Settings, "" before one.
  readonly checkMessage: string;
  checkForUpdates(): Promise<void>;
  openNotes(): void;
  openHistory(): void;
  restartApp(): Promise<void>;
  openBugReport(): Promise<void>;
}

/// What delivers updates when the app does not, named for a sentence.
export function updateSourceName(channel: UpdateChannel): string {
  return channel === "flatpak" ? "Flatpak" : "your package manager";
}

/// What to do about a newer version when the app cannot install it itself.
export function externalUpdateHint(channel: UpdateChannel): string {
  return channel === "flatpak"
    ? "Run flatpak update, or install the new .flatpak from the Releases page if you downloaded this one."
    : "Update the package with your package manager once it carries the new version.";
}

const KEY = Symbol("app-shell");

export function provideAppShell(shell: AppShell): void {
  setContext(KEY, shell);
}

export function useAppShell(): AppShell {
  return getContext<AppShell>(KEY);
}
