// Temperature presentation shared by the desktop Health tile and the phone's
// Diagnostics card. It only restates what the TV reported: a sensor's own
// threshold is used only when it belongs to the same reading as the scalar,
// and an unreported status stays "not reported" rather than becoming "fine".

/** One thermal reading as core's `HealthReport.temperature_reading` serializes it. */
export interface TemperatureReading {
  celsius: number;
  source: string;
  sensor_name: string | null;
  sensor_type: string | null;
  status: number | null;
  throttling_c: number | null;
  shutdown_c: number | null;
}

/** The thermal fields of a health report; older backends send only the scalar. */
export interface ThermalReport {
  temperature_c?: number | null;
  temperature_reading?: TemperatureReading | null;
  thermal_status?: number | null;
}

const finite = (value: unknown): value is number => typeof value === 'number' && Number.isFinite(value);
export const metricNumber = (value: number) => String(Math.round(value * 10) / 10);

/** Display unit for temperatures. TVs always report Celsius; Celsius is the default. */
export type TemperatureUnit = 'C' | 'F';
const inUnit = (celsius: number, unit: TemperatureUnit) => (unit === 'F' ? celsius * 9 / 5 + 32 : celsius);
/** A reported temperature in the chosen unit, to one decimal place unless `whole`. */
export function formatTemperature(celsius: number, unit: TemperatureUnit = 'C', { whole = false, space = true } = {}) {
  const value = inUnit(celsius, unit);
  return `${whole ? Math.round(value) : metricNumber(value)}${space ? ' ' : ''}°${unit}`;
}
/** A difference between two temperatures: a Fahrenheit degree is 5/9 of a Celsius one, with no offset. */
export const formatTemperatureDifference = (celsius: number, unit: TemperatureUnit = 'C') =>
  `${metricNumber(unit === 'F' ? celsius * 9 / 5 : celsius)}°${unit}`;

const statusNames = [
  'No throttling reported',
  'Light throttling',
  'Moderate throttling',
  'Severe throttling',
  'Critical thermal status',
  'Thermal emergency',
  'Thermal shutdown reported',
];
const statusHelp = [
  "No throttling was reported for this reading. That doesn't tell us whether the temperature is safe.",
  'Performance may be slightly reduced to control heat.',
  'Pause demanding apps and check again.',
  'Performance may drop noticeably. Pause demanding apps and check again.',
  'Pause demanding apps and give the TV time to cool down.',
  "Stop demanding apps and follow the TV's warnings.",
  "Android reports a thermal shutdown condition. Stop demanding apps and follow the TV's warnings.",
];
const validStatus = (value: unknown): value is number => finite(value) && Number.isInteger(value) && value >= 0 && value <= 6;

export function temperatureContext(report: ThermalReport | null | undefined, unit: TemperatureUnit = 'C') {
  const value = finite(report?.temperature_c) ? report.temperature_c : null;
  const candidate = report?.temperature_reading;
  // Never attach another value's sensor/threshold context to a legacy scalar.
  const reading = candidate && value != null && candidate.celsius === value ? candidate : null;
  const deviceStatus = validStatus(report?.thermal_status) ? report.thermal_status : null;
  const sensorStatus = validStatus(reading?.status) ? reading.status : null;
  const status = deviceStatus ?? sensorStatus;
  const rawName = reading?.sensor_name;
  const indexed = rawName?.match(/^(CPU|GPU) temperatures\[(\d+)\]$/);
  const name = indexed ? `${indexed[1]} ${Number(indexed[2]) + 1}` : rawName;
  const kind = reading?.sensor_type;
  const sensor = indexed ? name! : name && kind && name.toLowerCase() !== kind.toLowerCase() ? `${kind} · ${name}` : name || kind || 'Sensor unknown';
  const cached = reading?.source === 'thermalservice_cached';
  const source = reading?.source === 'thermalservice_current' ? 'Live sensors'
    : cached ? 'Cached sensors'
    : reading?.source === 'thermalservice' ? 'Android sensors'
    : reading?.source === 'hardware_properties' ? 'CPU/GPU' : null;
  const throttle = finite(reading?.throttling_c) && reading.throttling_c > 0 ? reading.throttling_c : null;
  const shutdown = finite(reading?.shutdown_c) && reading.shutdown_c > 0 ? reading.shutdown_c : null;
  let comparison: string | null = null;
  let compactComparison: string | null = null;
  if (value != null && throttle != null) {
    const difference = value - throttle;
    // Decide "at" on the shown number, so a gap that rounds to 0 never reads "0° above".
    const gap = formatTemperatureDifference(Math.abs(difference), unit);
    if (Number.parseFloat(gap) === 0) {
      comparison = 'At sensor threshold';
      compactComparison = 'At threshold';
    } else {
      const dir = difference > 0 ? 'above' : 'below';
      comparison = `${gap} ${dir} sensor threshold`;
      compactComparison = `${gap} ${dir}`;
    }
  }
  let resolvedStatusHelp: string;
  if (cached && deviceStatus == null) {
    resolvedStatusHelp = sensorStatus != null && sensorStatus >= 2
      ? `This status comes from an earlier reading and may have changed. ${statusHelp[sensorStatus]}`
      : 'This status comes from an earlier reading and may have changed.';
  } else if (deviceStatus != null && deviceStatus < 2 && sensorStatus != null && sensorStatus >= 2) {
    resolvedStatusHelp = cached
      ? `This status comes from an earlier reading and may have changed. ${statusHelp[sensorStatus]}`
      : statusHelp[sensorStatus];
  } else if (status == null) {
    resolvedStatusHelp = throttle != null
      ? "Android didn't report a severity level. The limits shown belong to this sensor."
      : "Temperature alone can't tell you whether the TV is overheating. Android didn't report a severity level.";
  } else {
    resolvedStatusHelp = statusHelp[status];
  }
  return {
    value, sensor, source, throttle, shutdown, comparison, compactComparison, cached,
    thresholdHelp: throttle == null ? null : "Throttling can start below this temperature. Android doesn't say which severity this threshold represents.",
    deviceStatus, sensorStatus,
    sensorStatusLabel: sensorStatus == null ? null : statusNames[sensorStatus],
    status, statusScope: deviceStatus != null ? 'TV' : cached ? 'Cached sensor' : 'Sensor',
    statusLabel: status == null ? 'Thermal status not reported' : statusNames[status],
    statusHelp: resolvedStatusHelp,
  };
}
