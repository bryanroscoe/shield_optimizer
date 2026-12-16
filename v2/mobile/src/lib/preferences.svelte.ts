import type { TemperatureUnit } from "../../../shared/health";
import type { RemoteTransportPref } from "./remote2Types";

const TEMPERATURE_UNIT_KEY = "atv.temperatureUnit.v1";
const REMOTE_SCREEN_VIEW_KEY = "atv.remoteScreenView.v1";
const REMOTE_TRANSPORT_PREF_KEY = "atv.remoteTransportPref.v1";
const PERFORMANCE_TUNING_KEY = "atv.performanceTuning.v1";

function storedTemperatureUnit(): TemperatureUnit {
  try {
    return localStorage.getItem(TEMPERATURE_UNIT_KEY) === "F" ? "F" : "C";
  } catch {
    return "C";
  }
}

function storedRemoteScreenView(): boolean {
  try {
    return localStorage.getItem(REMOTE_SCREEN_VIEW_KEY) === "1";
  } catch {
    return false;
  }
}

function storedRemoteTransportPref(): RemoteTransportPref {
  try {
    const raw = localStorage.getItem(REMOTE_TRANSPORT_PREF_KEY);
    return raw === "adb" || raw === "remote2" ? raw : "auto";
  } catch {
    return "auto";
  }
}

function storedPerformanceTuning(): boolean {
  try {
    return localStorage.getItem(PERFORMANCE_TUNING_KEY) === "1";
  } catch {
    return false;
  }
}

/// Phone-local preferences. Apart from the opt-in screen view, remote
/// transport preference, and experimental performance tuning toggle, they
/// change how readings are shown, never what is read from or sent to a TV.
class Preferences {
  temperatureUnit = $state<TemperatureUnit>(storedTemperatureUnit());
  /// Experimental, off by default: Remote shows a picture of the TV screen,
  /// refreshed about once a second while Remote is open.
  remoteScreenView = $state(storedRemoteScreenView());
  remoteTransportPref = $state<RemoteTransportPref>(storedRemoteTransportPref());
  /// Experimental / Beta, off by default: shows Performance & memory tuning
  /// controls on Tweaks.
  performanceTuning = $state(storedPerformanceTuning());

  setTemperatureUnit(unit: TemperatureUnit) {
    this.temperatureUnit = unit;
    try {
      localStorage.setItem(TEMPERATURE_UNIT_KEY, unit);
    } catch {
      // Storage unavailable: the choice lasts until the app restarts.
    }
  }

  setRemoteScreenView(on: boolean) {
    this.remoteScreenView = on;
    try {
      localStorage.setItem(REMOTE_SCREEN_VIEW_KEY, on ? "1" : "0");
    } catch {
      // Storage unavailable: the choice lasts until the app restarts.
    }
  }

  setRemoteTransportPref(pref: RemoteTransportPref) {
    this.remoteTransportPref = pref;
    try {
      localStorage.setItem(REMOTE_TRANSPORT_PREF_KEY, pref);
    } catch {
      // Storage unavailable: the choice lasts until the app restarts.
    }
  }

  setPerformanceTuning(on: boolean) {
    this.performanceTuning = on;
    try {
      localStorage.setItem(PERFORMANCE_TUNING_KEY, on ? "1" : "0");
    } catch {
      // Storage unavailable: the choice lasts until the app restarts.
    }
  }
}

export const preferences = new Preferences();
