// Theme, auto-update, screen view, and experimental flags as one shared view,
// so the header's theme switch, Settings, Remote, and Tweaks stay in sync. All
// persist in localStorage (theme.ts, prefs.ts); this keeps controls on screen in step.
import { getThemePref, setThemePref, type ThemePref } from "$lib/theme";
import {
  getAutoUpdate,
  getPerformanceTuning,
  getScreenView,
  setAutoUpdate,
  setPerformanceTuning,
  setScreenView,
} from "$lib/prefs";

export const uiPrefs = $state({
  theme: "system" as ThemePref,
  autoUpdate: false,
  screenView: false,
  performanceTuning: false,
});

export function loadUiPrefs(): void {
  uiPrefs.theme = getThemePref();
  uiPrefs.autoUpdate = getAutoUpdate();
  uiPrefs.screenView = getScreenView();
  uiPrefs.performanceTuning = getPerformanceTuning();
}

export function chooseTheme(pref: ThemePref): void {
  uiPrefs.theme = pref;
  setThemePref(pref);
}

export function chooseAutoUpdate(enabled: boolean): void {
  uiPrefs.autoUpdate = enabled;
  setAutoUpdate(enabled);
}

export function chooseScreenView(enabled: boolean): void {
  uiPrefs.screenView = enabled;
  setScreenView(enabled);
}

export function choosePerformanceTuning(enabled: boolean): void {
  uiPrefs.performanceTuning = enabled;
  setPerformanceTuning(enabled);
}

export const THEMES: { id: ThemePref; label: string; title: string }[] = [
  { id: "system", label: "Auto", title: "Follow the system appearance" },
  { id: "light", label: "Light", title: "Always light" },
  { id: "dark", label: "Dark", title: "Always dark" },
];
