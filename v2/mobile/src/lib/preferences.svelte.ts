import type { TemperatureUnit } from "../../../shared/health";

const TEMPERATURE_UNIT_KEY = "atv.temperatureUnit.v1";

function storedTemperatureUnit(): TemperatureUnit {
  try {
    return localStorage.getItem(TEMPERATURE_UNIT_KEY) === "F" ? "F" : "C";
  } catch {
    return "C";
  }
}

/// Phone-local display preferences. They change how readings are shown,
/// never what is read from or sent to a TV.
class Preferences {
  temperatureUnit = $state<TemperatureUnit>(storedTemperatureUnit());

  setTemperatureUnit(unit: TemperatureUnit) {
    this.temperatureUnit = unit;
    try {
      localStorage.setItem(TEMPERATURE_UNIT_KEY, unit);
    } catch {
      // Storage unavailable: the choice lasts until the app restarts.
    }
  }
}

export const preferences = new Preferences();
