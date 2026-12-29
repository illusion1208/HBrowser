import { create } from "zustand";
import { listen } from "@tauri-apps/api/event";
import {
  pluginList,
  pluginRuns,
  pluginSchedulesList,
  type PluginInfo,
  type PluginLogLine,
  type PluginRunRecord,
  type PluginSchedule,
} from "./hubApi";

const MAX_CLIENT_LOGS = 600;

type PluginLogEvent = {
  run_id: string;
  plugin_id: string;
  entry: PluginLogLine;
};

type PluginStatusEvent = {
  record: PluginRunRecord;
};

type AutomationHubState = {
  plugins: PluginInfo[];
  runs: PluginRunRecord[];
  schedules: PluginSchedule[];
  selectedPluginId: string | null;
  activeRunId: string | null;
  loading: boolean;
  error: string | null;
  subscribed: boolean;
  init: () => Promise<void>;
  refresh: () => Promise<void>;
  refreshRuns: () => Promise<void>;
  refreshSchedules: () => Promise<void>;
  selectPlugin: (id: string | null) => void;
  setActiveRun: (runId: string | null) => void;
  upsertRun: (record: PluginRunRecord) => void;
};

function mergeRun(runs: PluginRunRecord[], incoming: PluginRunRecord): PluginRunRecord[] {
  const idx = runs.findIndex((r) => r.run_id === incoming.run_id);
  if (idx < 0) {
    return [incoming, ...runs].slice(0, 60);
  }
  const existing = runs[idx];
  const next = runs.slice();
  next[idx] = {
    ...incoming,
    logs: incoming.logs.length >= existing.logs.length ? incoming.logs : existing.logs,
  };
  return next;
}

export const useAutomationHub = create<AutomationHubState>((set, get) => ({
  plugins: [],
  runs: [],
  schedules: [],
  selectedPluginId: null,
  activeRunId: null,
  loading: false,
  error: null,
  subscribed: false,

  init: async () => {
    if (!get().subscribed && "__TAURI_INTERNALS__" in window) {
      set({ subscribed: true });
      void listen<PluginLogEvent>("plugin:log", (e) => {
        const { run_id, entry } = e.payload;
        set((s) => {
          const idx = s.runs.findIndex((r) => r.run_id === run_id);
          if (idx < 0) return s;
          const prev = s.runs[idx];
          const logs =
            prev.logs.length >= MAX_CLIENT_LOGS
              ? [...prev.logs.slice(prev.logs.length + 1 - MAX_CLIENT_LOGS), entry]
              : [...prev.logs, entry];
          const next = s.runs.slice();
          next[idx] = { ...prev, logs };
          return { runs: next };
        });
      });
      void listen<PluginStatusEvent>("plugin:status", (e) => {
        const rec = e.payload.record;
        set((s) => ({
          runs: mergeRun(s.runs, rec),
        }));
      });
      void listen("plugin:schedules_changed", () => {
        void get().refreshSchedules();
      });
    }
    await get().refresh();
  },

  refresh: async () => {
    set({ loading: true, error: null });
    try {
      const [plugins, runs, schedules] = await Promise.all([
        pluginList(),
        pluginRuns(),
        pluginSchedulesList(),
      ]);
      const curSel = get().selectedPluginId;
      const nextSel =
        curSel && plugins.some((p) => p.id === curSel)
          ? curSel
          : plugins[0]?.id ?? null;
      set({ plugins, runs, schedules, selectedPluginId: nextSel, loading: false });
    } catch (e) {
      set({ error: String(e), loading: false });
    }
  },

  refreshRuns: async () => {
    try {
      const runs = await pluginRuns();
      set({ runs });
    } catch {
      // ignore transient error
    }
  },

  refreshSchedules: async () => {
    try {
      const schedules = await pluginSchedulesList();
      set({ schedules });
    } catch {
      // ignore transient error
    }
  },

  selectPlugin: (id) => set({ selectedPluginId: id }),
  setActiveRun: (runId) => set({ activeRunId: runId }),
  upsertRun: (record) => set((s) => ({ runs: mergeRun(s.runs, record) })),
}));
