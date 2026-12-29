import { invoke } from "@tauri-apps/api/core";

export type PluginArgKind =
  | "text"
  | "textarea"
  | "number"
  | "boolean"
  | "select"
  | "file"
  | "folder";

export type PluginArgSpec = {
  name: string;
  flag: string;
  label: string;
  kind: PluginArgKind | string;
  required: boolean;
  default_value: string;
  placeholder: string;
  options: string[];
  help: string;
};

export type PluginActionSpec = {
  id: string;
  label: string;
  description: string;
  subcommand: string | null;
  uses_profile: boolean;
  profile_flag: string | null;
  args: PluginArgSpec[];
};

export type PluginInfo = {
  id: string;
  name: string;
  description: string;
  version: string;
  source: "plugin" | string;
  category: "browser" | "network" | "account" | "utility" | "custom" | string;
  root_dir: string;
  entry_path: string;
  runtime: "python" | "node" | "shell" | string;
  has_doc: boolean;
  readonly: boolean;
  actions: PluginActionSpec[];
};

export type PluginRunRequest = {
  plugin_id: string;
  action_id: string;
  profile_ids: string[];
  args: Record<string, string>;
  extra_args: string;
  ensure_cdp: boolean;
};

export type PluginLogLine = {
  ts_ms: number;
  stream: "stdout" | "stderr" | "system" | string;
  line: string;
};

export type PluginRunRecord = {
  run_id: string;
  plugin_id: string;
  plugin_name: string;
  action_id: string;
  action_label: string;
  profile_id: string | null;
  profile_name: string | null;
  status: "running" | "success" | "failed" | "stopped" | string;
  started_at_ms: number;
  finished_at_ms: number | null;
  exit_code: number | null;
  trigger: "manual" | "schedule" | string;
  schedule_id: string | null;
  logs: PluginLogLine[];
};

export type PluginSchedule = {
  id: string;
  name: string;
  enabled: boolean;
  plugin_id: string;
  action_id: string;
  profile_ids: string[];
  args: Record<string, string>;
  extra_args: string;
  ensure_cdp: boolean;
  kind: "interval" | "daily" | string;
  interval_minutes: number | null;
  daily_time: string | null;
  last_run_at_ms: number | null;
  last_status: string | null;
  next_run_at_ms: number | null;
};

export const pluginList = () => invoke<PluginInfo[]>("plugin_list");

export const pluginRestoreDefaults = (force = false) =>
  invoke<PluginInfo[]>("plugin_restore_defaults", { force });

export const pluginReadDoc = (pluginId: string) =>
  invoke<string>("plugin_read_doc", { pluginId });

export const pluginImport = (srcPath: string) =>
  invoke<PluginInfo>("plugin_import", { srcPath });

export const pluginCreateTemplate = (name: string, runtime: "python" | "node") =>
  invoke<PluginInfo>("plugin_create_template", { name, runtime });

export const pluginDelete = (pluginId: string) =>
  invoke<void>("plugin_delete", { pluginId });

export const pluginRun = (req: PluginRunRequest) =>
  invoke<PluginRunRecord[]>("plugin_run", { req });

export const pluginStop = (runId: string) =>
  invoke<boolean>("plugin_stop", { runId });

export const pluginRuns = () => invoke<PluginRunRecord[]>("plugin_runs");

export const pluginClearHistory = () => invoke<void>("plugin_clear_history");

export const pluginSchedulesList = () =>
  invoke<PluginSchedule[]>("plugin_schedules_list");

export const pluginScheduleSave = (schedule: PluginSchedule) =>
  invoke<PluginSchedule>("plugin_schedule_save", { schedule });

export const pluginScheduleDelete = (id: string) =>
  invoke<void>("plugin_schedule_delete", { id });

export const pluginScheduleToggle = (id: string, enabled: boolean) =>
  invoke<PluginSchedule>("plugin_schedule_toggle", { id, enabled });
