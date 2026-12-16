export type CachedProcessCap = "moderate" | "strict" | "reset";

export type TuningToggleState = "on" | "off" | "custom";

export type WakeupBackend = "global_constants" | "device_config" | "unsupported";

export type PerformanceTuningAction =
  | { kind: "background_process_cap"; preset: CachedProcessCap }
  | { kind: "app_compaction"; enabled: boolean }
  | { kind: "slow_service_restarts"; enabled: boolean }
  | { kind: "bg_cpu_limit"; enabled: boolean }
  | { kind: "fewer_wakeups"; enabled: boolean };

export interface PerformanceTuningState {
  device_config_supported: boolean;
  max_cached_processes_override: string | null;
  use_compaction_live: boolean | null;
  use_compaction_override: string | null;
  slow_service_restarts: TuningToggleState;
  bg_cpu_limit: TuningToggleState;
  activity_manager_constants: string | null;
  fewer_wakeups: TuningToggleState;
  alarm_wakeups: TuningToggleState | null;
  alarm_backend: WakeupBackend;
  jobscheduler_wakeups: TuningToggleState | null;
  jobscheduler_backend: WakeupBackend;
  alarm_manager_constants: string | null;
  job_scheduler_constants: string | null;
}

export interface PerformanceTuningResult {
  ok: boolean;
  unsupported: boolean;
  message: string;
}
