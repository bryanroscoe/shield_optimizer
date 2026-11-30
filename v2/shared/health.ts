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

const statusNames = ['No throttling reported', 'Light throttling', 'Moderate throttling', 'Severe throttling', 'Critical thermal status', 'Emergency thermal status', 'Shutdown thermal status'];
const statusHelp = [
  'No thermal throttling is reported in this snapshot; this is not a temperature safety rating.',
  'The device reports light thermal limiting.',
  'The device reports thermal limiting. Reduce heavy workloads and recheck.',
  'Thermal limits can noticeably reduce performance. Pause heavy workloads and recheck.',
  'The device reports strong thermal limiting. Pause heavy workloads and let it cool.',
  'The device reports an emergency condition. Stop heavy workloads and follow its warnings.',
  'The device reports a shutdown condition. Stop heavy workloads and follow its warnings.',
];
const validStatus = (value: unknown): value is number => finite(value) && Number.isInteger(value) && value >= 0 && value <= 6;

export function temperatureContext(report: ThermalReport | null | undefined, unit: TemperatureUnit = 'C') {
  const value = finite(report?.temperature_c) ? report.temperature_c : null;
  const candidate = report?.temperature_reading;
  // Never attach another value's sensor/threshold context to a legacy scalar.
  const reading = candidate && value != null && candidate.celsius === value ? candidate : null;
  const deviceStatus = report?.thermal_status;
  const sensorStatus = validStatus(reading?.status) ? reading.status : null;
  const status = validStatus(deviceStatus) ? deviceStatus : sensorStatus;
  const rawName = reading?.sensor_name;
  const indexed = rawName?.match(/^(CPU|GPU) temperatures\[(\d+)\]$/);
  const name = indexed ? `${indexed[1]} reading ${Number(indexed[2]) + 1}` : rawName;
  const kind = reading?.sensor_type;
  const sensor = indexed ? name! : name && kind && name.toLowerCase() !== kind.toLowerCase() ? `${kind} · ${name}` : name || kind || 'Sensor not reported';
  const cached = reading?.source === 'thermalservice_cached';
  const source = reading?.source === 'thermalservice_current' ? 'Current Android thermal sensors'
    : cached ? 'Cached Android thermal sensors'
    : reading?.source === 'thermalservice' ? 'Android thermal sensors'
    : reading?.source === 'hardware_properties' ? 'CPU/GPU hardware report' : null;
  const throttle = finite(reading?.throttling_c) && reading.throttling_c > 0 ? reading.throttling_c : null;
  const shutdown = finite(reading?.shutdown_c) && reading.shutdown_c > 0 ? reading.shutdown_c : null;
  let comparison: string | null = null;
  if (value != null && throttle != null) {
    const difference = value - throttle;
    // Decide "at" on the shown number, so a gap that rounds to 0 never reads "0° above".
    const gap = formatTemperatureDifference(Math.abs(difference), unit);
    comparison = Number.parseFloat(gap) === 0 ? 'At reported sensor threshold'
      : `${gap} ${difference > 0 ? 'above' : 'below'} reported sensor threshold`;
  }
  return {
    value, sensor, source, throttle, shutdown, comparison, cached,
    thresholdHelp: throttle == null ? null : "Throttling may already be active below this value. The report does not identify this threshold's severity.",
    deviceStatus: validStatus(deviceStatus) ? deviceStatus : null, sensorStatus,
    sensorStatusLabel: sensorStatus == null ? null : statusNames[sensorStatus],
    status, statusScope: validStatus(deviceStatus) ? 'Device status' : cached ? 'Cached sensor status' : 'Selected sensor status',
    statusLabel: status == null ? 'Thermal status not reported' : statusNames[status],
    statusHelp: cached && !validStatus(deviceStatus) ? 'This cached sensor status may not reflect current thermal conditions.' : status == null ? (throttle != null ? 'No severity level was supplied; the limits below belong to this reported sensor.' : 'A temperature alone does not establish overheating. No device-specific severity was supplied.') : statusHelp[status],
  };
}
