import { useEffect, useMemo, useRef, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import {
  Badge,
  Button,
  Card,
  CopyButton,
  DialogModal,
  EmptyState,
  IconButton,
  Input,
  SegmentControl,
  Select,
  Switch,
  Textarea,
  cn,
} from "@proxyshard/shardx-ui-kit";
import { PageBody, PageHeader } from "../../widgets/PageHeader";
import {
  AddIcon,
  ClockIcon,
  DeleteIcon,
  DocsIcon,
  FolderIcon,
  NavAutomationIcon,
  PlayIcon,
  RefreshIcon,
  StopIcon,
  UploadIcon,
} from "../../shared/icons";
import { confirmModal } from "../../shared/model/confirm";
import { toast } from "../../shared/model/toast";
import { clip } from "../../shared/lib/clipboard";
import { useProfile } from "../../entities/profile";
import {
  pluginClearHistory,
  pluginCreateTemplate,
  pluginDelete,
  pluginImport,
  pluginReadDoc,
  pluginRestoreDefaults,
  pluginRun,
  pluginScheduleDelete,
  pluginScheduleSave,
  pluginScheduleToggle,
  pluginStop,
  type PluginActionSpec,
  type PluginArgSpec,
  type PluginInfo,
  type PluginRunRecord,
  type PluginSchedule,
} from "./hubApi";
import { useAutomationHub } from "./useAutomationHub";

type HubTab = "plugins" | "schedules" | "history";
type CategoryFilter = "all" | "browser" | "network" | "account" | "utility" | "custom";

function formatTime(ms: number | null | undefined): string {
  if (!ms) return "—";
  try {
    return new Date(ms).toLocaleString("vi-VN", {
      hour12: false,
      day: "2-digit",
      month: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
    });
  } catch {
    return "—";
  }
}

function formatDuration(startMs: number, endMs: number | null): string {
  const diff = Math.max(0, (endMs ?? Date.now()) - startMs);
  const secs = Math.floor(diff / 1000);
  if (secs < 60) return `${secs}s`;
  const mins = Math.floor(secs / 60);
  return `${mins}m ${secs % 60}s`;
}

function statusBadgeMeta(status: string): {
  color: "primary" | "success" | "error" | "warning" | "gray";
  label: string;
} {
  switch (status) {
    case "running":
      return { color: "primary", label: "Đang chạy" };
    case "success":
      return { color: "success", label: "Thành công" };
    case "failed":
      return { color: "error", label: "Lỗi" };
    case "stopped":
      return { color: "warning", label: "Đã dừng" };
    default:
      return { color: "gray", label: status || "Không rõ" };
  }
}

function categoryLabel(cat: string): string {
  switch (cat) {
    case "browser":
      return "Trình duyệt";
    case "network":
      return "Mạng";
    case "account":
      return "Tài khoản";
    case "utility":
      return "Tiện ích";
    default:
      return "Tùy chỉnh";
  }
}

function categoryBadgeColor(cat: string): "primary" | "information" | "success" | "warning" | "gray" {
  switch (cat) {
    case "browser":
      return "primary";
    case "network":
      return "information";
    case "account":
      return "success";
    case "utility":
      return "warning";
    default:
      return "gray";
  }
}

function defaultArgsFor(action: PluginActionSpec | undefined): Record<string, string> {
  const out: Record<string, string> = {};
  if (!action) return out;
  for (const a of action.args) {
    if (a.default_value) out[a.name] = a.default_value;
  }
  return out;
}

export function AutomationHub() {
  const init = useAutomationHub((s) => s.init);
  const refresh = useAutomationHub((s) => s.refresh);
  const plugins = useAutomationHub((s) => s.plugins);
  const runs = useAutomationHub((s) => s.runs);
  const schedules = useAutomationHub((s) => s.schedules);
  const selectedPluginId = useAutomationHub((s) => s.selectedPluginId);
  const activeRunId = useAutomationHub((s) => s.activeRunId);
  const loading = useAutomationHub((s) => s.loading);
  const error = useAutomationHub((s) => s.error);
  const selectPlugin = useAutomationHub((s) => s.selectPlugin);
  const setActiveRun = useAutomationHub((s) => s.setActiveRun);
  const upsertRun = useAutomationHub((s) => s.upsertRun);

  const profiles = useProfile((s) => s.profiles);
  const runningProfiles = useProfile((s) => s.running);

  const [tab, setTab] = useState<HubTab>("plugins");
  const [search, setSearch] = useState("");
  const [category, setCategory] = useState<CategoryFilter>("all");
  const [importing, setImporting] = useState(false);

  const [actionId, setActionId] = useState("");
  const [profileIds, setProfileIds] = useState<string[]>([]);
  const [addProfileId, setAddProfileId] = useState("");
  const [argValues, setArgValues] = useState<Record<string, string>>({});
  const [extraArgs, setExtraArgs] = useState("");
  const [ensureCdp, setEnsureCdp] = useState(true);
  const [launching, setLaunching] = useState(false);

  const [templateOpen, setTemplateOpen] = useState(false);
  const [docModal, setDocModal] = useState<{ title: string; content: string } | null>(null);
  const [scheduleModal, setScheduleModal] = useState<{
    editing: PluginSchedule | null;
    plugin: PluginInfo;
    actionId: string;
    profileIds: string[];
    args: Record<string, string>;
    extraArgs: string;
    ensureCdp: boolean;
  } | null>(null);

  const logEndRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    void init();
  }, [init]);

  const selectedPlugin = useMemo(
    () => plugins.find((p) => p.id === selectedPluginId) ?? plugins[0] ?? null,
    [plugins, selectedPluginId],
  );

  const selectedAction = useMemo(
    () =>
      selectedPlugin?.actions.find((a) => a.id === actionId) ??
      selectedPlugin?.actions[0],
    [selectedPlugin, actionId],
  );

  useEffect(() => {
    if (!selectedPlugin) return;
    const first = selectedPlugin.actions[0];
    setActionId(first?.id ?? "");
    setArgValues(defaultArgsFor(first));
    setExtraArgs("");
    if (profileIds.length === 0 && profiles[0]) {
      setProfileIds([profiles[0].id]);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps -- reset form only when switching plugin
  }, [selectedPlugin?.id]);

  const handleActionChange = (nextActionId: string) => {
    setActionId(nextActionId);
    const act = selectedPlugin?.actions.find((a) => a.id === nextActionId);
    setArgValues(defaultArgsFor(act));
  };

  const filteredPlugins = useMemo(() => {
    const q = search.trim().toLowerCase();
    return plugins.filter((p) => {
      if (category !== "all" && p.category !== category) return false;
      if (!q) return true;
      return (
        p.name.toLowerCase().includes(q) ||
        p.id.toLowerCase().includes(q) ||
        p.description.toLowerCase().includes(q)
      );
    });
  }, [plugins, search, category]);

  const runningCountByPlugin = useMemo(() => {
    const m: Record<string, number> = {};
    for (const r of runs) {
      if (r.status === "running") m[r.plugin_id] = (m[r.plugin_id] ?? 0) + 1;
    }
    return m;
  }, [runs]);

  const activeRun = useMemo(() => {
    if (activeRunId) {
      const exact = runs.find((r) => r.run_id === activeRunId);
      if (exact) return exact;
    }
    if (selectedPlugin) {
      return runs.find((r) => r.plugin_id === selectedPlugin.id) ?? null;
    }
    return runs[0] ?? null;
  }, [runs, activeRunId, selectedPlugin]);

  useEffect(() => {
    logEndRef.current?.scrollIntoView({ behavior: "smooth", block: "end" });
  }, [activeRun?.run_id, activeRun?.logs.length]);

  const runningForSelected = useMemo(
    () =>
      selectedPlugin
        ? runs.filter((r) => r.plugin_id === selectedPlugin.id && r.status === "running")
        : [],
    [runs, selectedPlugin],
  );

  const handleImport = async () => {
    setImporting(true);
    try {
      const picked = await openDialog({
        title: "Chọn file plugin .zip",
        multiple: false,
        filters: [{ name: "Plugin archive", extensions: ["zip"] }],
      });
      if (!picked || typeof picked !== "string") return;
      const imported = await pluginImport(picked);
      await refresh();
      selectPlugin(imported.id);
      toast.ok(`Đã import plugin “${imported.name}”.`);
    } catch (e) {
      toast.fail({ title: "Import plugin thất bại", detail: e });
    } finally {
      setImporting(false);
    }
  };

  const handleImportFolder = async () => {
    setImporting(true);
    try {
      const picked = await openDialog({
        title: "Chọn thư mục plugin",
        directory: true,
        multiple: false,
      });
      if (!picked || typeof picked !== "string") return;
      const imported = await pluginImport(picked);
      await refresh();
      selectPlugin(imported.id);
      toast.ok(`Đã import plugin “${imported.name}”.`);
    } catch (e) {
      toast.fail({ title: "Import thư mục plugin thất bại", detail: e });
    } finally {
      setImporting(false);
    }
  };

  const handleRestoreDefaults = async () => {
    try {
      await pluginRestoreDefaults(true);
      await refresh();
      toast.ok("Đã khôi phục các plugin mặc định còn thiếu.");
    } catch (e) {
      toast.fail({ title: "Không khôi phục được plugin mặc định", detail: e });
    }
  };

  const handleOpenDoc = async (plugin: PluginInfo) => {
    try {
      const content = await pluginReadDoc(plugin.id);
      setDocModal({
        title: `${plugin.name} — Tài liệu`,
        content: content || "Plugin chưa có file SKILL.md hoặc README.md.",
      });
    } catch (e) {
      toast.fail({ title: "Không đọc được tài liệu", detail: e });
    }
  };

  const handleDeletePlugin = async (plugin: PluginInfo) => {
    const ok = await confirmModal({
      title: `Xóa plugin “${plugin.name}”?`,
      message: "Thư mục plugin trong portable-data/plugins sẽ bị xóa vĩnh viễn.",
      confirmLabel: "Xóa plugin",
      danger: true,
    });
    if (!ok) return;
    try {
      await pluginDelete(plugin.id);
      await refresh();
      toast.ok(`Đã xóa plugin “${plugin.name}”.`);
    } catch (e) {
      toast.fail({ title: "Xóa plugin thất bại", detail: e });
    }
  };

  const handleRun = async () => {
    if (!selectedPlugin || !selectedAction) return;
    setLaunching(true);
    try {
      const created = await pluginRun({
        plugin_id: selectedPlugin.id,
        action_id: selectedAction.id,
        profile_ids: selectedAction.uses_profile ? profileIds : [],
        args: argValues,
        extra_args: extraArgs,
        ensure_cdp: selectedAction.uses_profile && ensureCdp,
      });
      for (const rec of created) upsertRun(rec);
      if (created[0]) setActiveRun(created[0].run_id);
      toast.ok(`Đã khởi chạy ${selectedPlugin.name} → ${selectedAction.label}.`);
    } catch (e) {
      toast.fail({ title: "Không thể chạy plugin", detail: e });
    } finally {
      setLaunching(false);
    }
  };

  const handleStopRun = async (runId: string) => {
    try {
      await pluginStop(runId);
      toast.ok("Đã gửi lệnh dừng tiến trình.");
    } catch (e) {
      toast.fail({ title: "Không thể dừng tiến trình", detail: e });
    }
  };

  const handlePickArgPath = async (arg: PluginArgSpec) => {
    try {
      const picked = await openDialog({
        title: arg.label,
        directory: arg.kind === "folder",
        multiple: false,
      });
      if (picked && typeof picked === "string") {
        setArgValues((prev) => ({ ...prev, [arg.name]: picked }));
      }
    } catch {
      // cancelled
    }
  };

  const handleClearHistory = async () => {
    try {
      await pluginClearHistory();
      await refresh();
      toast.ok("Đã xóa lịch sử chạy.");
    } catch (e) {
      toast.fail({ title: "Không xóa được lịch sử", detail: e });
    }
  };

  const logText = useMemo(
    () =>
      (activeRun?.logs ?? [])
        .map((l) => `[${formatTime(l.ts_ms)}] [${l.stream}] ${l.line}`)
        .join("\n"),
    [activeRun],
  );

  const profileOptions = useMemo(
    () =>
      profiles.map((p) => ({
        value: p.id,
        label: p.name,
        hint: runningProfiles[p.id] ? "Đang mở" : undefined,
      })),
    [profiles, runningProfiles],
  );

  return (
    <>
      <PageHeader
        title="Automation"
        after={
          <div className="flex flex-wrap items-center gap-2">
            {plugins.length < 5 && (
              <Button
                variant="neutral"
                mode="ghost"
                size="xsmall"
                leftIcon={<RefreshIcon className="size-3.5" />}
                onClick={() => void handleRestoreDefaults()}
              >
                Khôi phục mặc định
              </Button>
            )}
            <Button
              variant="neutral"
              mode="stroke"
              size="xsmall"
              leftIcon={<AddIcon className="size-3.5" />}
              onClick={() => setTemplateOpen(true)}
            >
              Tạo plugin mẫu
            </Button>
            <Button
              variant="neutral"
              mode="stroke"
              size="xsmall"
              leftIcon={<UploadIcon className="size-3.5" />}
              disabled={importing}
              onClick={() => void handleImport()}
            >
              Import .zip
            </Button>
            <Button
              variant="neutral"
              mode="stroke"
              size="xsmall"
              leftIcon={<FolderIcon className="size-3.5" />}
              disabled={importing}
              onClick={() => void handleImportFolder()}
            >
              Import thư mục
            </Button>
            <IconButton
              label="Làm mới danh sách"
              variant="neutral"
              mode="ghost"
              size="xsmall"
              icon={<RefreshIcon className={cn("size-3.5", loading && "animate-spin")} />}
              onClick={() => void refresh()}
            />
          </div>
        }
      />

      <PageBody>
        <div className="flex flex-col gap-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <SegmentControl
              fit
              semantics="tabs"
              size="xsmall"
              aria-label="Mục Automation"
              value={tab}
              onChange={(v) => setTab(v as HubTab)}
              items={[
                { value: "plugins", label: `Plugins (${plugins.length})` },
                { value: "schedules", label: `Lịch chạy (${schedules.length})` },
                { value: "history", label: `Lịch sử chạy (${runs.length})` },
              ]}
            />
            <span className="text-help text-text-soft-400">
              Quản lý & chạy plugin riêng trong <code className="mono">portable-data/plugins</code>
            </span>
          </div>

          {error && (
            <Card padding="md" className="bg-error-tint! text-body text-text-strong-950">
              Không tải được dữ liệu Automation Hub: {error}
            </Card>
          )}

          {tab === "plugins" && (
            <div className="grid grid-cols-1 gap-4 lg:grid-cols-[310px_minmax(0,1fr)]">
              {/* Left list */}
              <div className="flex flex-col gap-2.5">
                <Input
                  inputSize="xsmall"
                  placeholder="Tìm plugin..."
                  value={search}
                  onChange={(e) => setSearch(e.target.value)}
                />
                <SegmentControl
                  fit
                  size="xsmall"
                  aria-label="Lọc nhóm plugin"
                  value={category}
                  onChange={(v) => setCategory(v as CategoryFilter)}
                  items={[
                    { value: "all", label: "Tất cả" },
                    { value: "browser", label: "Trình duyệt" },
                    { value: "network", label: "Mạng" },
                    { value: "account", label: "Tài khoản" },
                    { value: "utility", label: "Tiện ích" },
                    { value: "custom", label: "Khác" },
                  ]}
                />

                {filteredPlugins.length === 0 ? (
                  <Card padding="md">
                    <EmptyState
                      icon={<NavAutomationIcon />}
                      title="Chưa có plugin phù hợp"
                      hint="Tạo plugin mẫu, import file .zip / thư mục, hoặc khôi phục bộ plugin mặc định."
                      action={{
                        label: "Khôi phục mặc định",
                        icon: <RefreshIcon />,
                        onClick: () => void handleRestoreDefaults(),
                      }}
                    />
                  </Card>
                ) : (
                  <div className="flex flex-col gap-2">
                    {filteredPlugins.map((p) => {
                      const active = selectedPlugin?.id === p.id;
                      const runCount = runningCountByPlugin[p.id] ?? 0;
                      return (
                        <Card
                          key={p.id}
                          padding="sm"
                          onClick={() => selectPlugin(p.id)}
                          role="button"
                          tabIndex={0}
                          onKeyDown={(e) => {
                            if (e.key === "Enter" || e.key === " ") {
                              e.preventDefault();
                              selectPlugin(p.id);
                            }
                          }}
                          className={cn(
                            "cursor-pointer border transition-colors",
                            active
                              ? "border-primary-base bg-bg-weak-50"
                              : "border-stroke-soft-200 hover:bg-bg-weak-50",
                          )}
                        >
                          <div className="flex items-start justify-between gap-2">
                            <div className="min-w-0">
                              <div className="flex items-center gap-1.5">
                                <span className="truncate text-ui font-medium text-text-strong-950">
                                  {p.name}
                                </span>
                                {runCount > 0 && (
                                  <Badge color="primary" size="small" shape="pill" dot>
                                    {runCount}
                                  </Badge>
                                )}
                              </div>
                              <p className="m-0 mt-0.5 line-clamp-2 text-help text-text-soft-400">
                                {p.description || p.id}
                              </p>
                            </div>
                          </div>
                          <div className="mt-2 flex flex-wrap items-center gap-1.5">
                            <Badge color={categoryBadgeColor(p.category)} size="small">
                              {categoryLabel(p.category)}
                            </Badge>
                            <span className="text-micro text-text-soft-400">
                              {p.runtime} · {p.actions.length} action
                            </span>
                          </div>
                        </Card>
                      );
                    })}
                  </div>
                )}
              </div>

              {/* Right runner */}
              <div className="flex min-w-0 flex-col gap-4">
                {!selectedPlugin ? (
                  <Card padding="md">
                    <EmptyState
                      icon={<NavAutomationIcon />}
                      title="Chọn một plugin"
                      hint="Chọn plugin ở danh sách bên trái để cấu hình tham số, chạy ngay hoặc đặt lịch."
                    />
                  </Card>
                ) : (
                  <>
                    <Card padding="md" className="flex flex-col gap-4">
                      <div className="flex flex-wrap items-start justify-between gap-3 border-b border-stroke-soft-200 pb-3">
                        <div className="min-w-0">
                          <div className="flex flex-wrap items-center gap-2">
                            <h2 className="m-0 text-panel-title text-text-strong-950">
                              {selectedPlugin.name}
                            </h2>
                            <Badge color={categoryBadgeColor(selectedPlugin.category)} size="small">
                              {categoryLabel(selectedPlugin.category)}
                            </Badge>
                            <Badge color="gray" size="small">
                              v{selectedPlugin.version}
                            </Badge>
                          </div>
                          <p className="m-0 mt-1 text-help text-text-sub-600">
                            {selectedPlugin.description || selectedPlugin.entry_path}
                          </p>
                        </div>
                        <div className="flex items-center gap-1.5">
                          {selectedPlugin.has_doc && (
                            <Button
                              variant="neutral"
                              mode="stroke"
                              size="xsmall"
                              leftIcon={<DocsIcon className="size-3.5" />}
                              onClick={() => void handleOpenDoc(selectedPlugin)}
                            >
                              Xem tài liệu
                            </Button>
                          )}
                          <IconButton
                            label="Mở thư mục plugin"
                            variant="neutral"
                            mode="stroke"
                            size="xsmall"
                            icon={<FolderIcon className="size-3.5" />}
                            onClick={() =>
                              void revealItemInDir(selectedPlugin.entry_path).catch((e) =>
                                toast.fail({ title: "Không mở được thư mục", detail: e }),
                              )
                            }
                          />
                          {!selectedPlugin.readonly && (
                            <IconButton
                              label="Xóa plugin"
                              variant="neutral"
                              mode="ghost"
                              size="xsmall"
                              icon={<DeleteIcon className="size-3.5" />}
                              onClick={() => void handleDeletePlugin(selectedPlugin)}
                            />
                          )}
                        </div>
                      </div>

                      {/* Action select */}
                      <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
                        <Select
                          label="Hành động (Action)"
                          size="xsmall"
                          value={selectedAction?.id ?? ""}
                          onChange={handleActionChange}
                          options={selectedPlugin.actions.map((a) => ({
                            value: a.id,
                            label: a.label,
                            hint: a.subcommand ?? undefined,
                          }))}
                        />
                        {selectedAction?.description && (
                          <div className="flex items-end pb-1">
                            <p className="m-0 text-help text-text-soft-400">
                              {selectedAction.description}
                            </p>
                          </div>
                        )}
                      </div>

                      {/* Profile picker */}
                      {selectedAction?.uses_profile && (
                        <div className="flex flex-col gap-2 rounded-control border border-stroke-soft-200 bg-bg-weak-50 p-3">
                          <div className="flex flex-wrap items-center justify-between gap-2">
                            <span className="text-ui font-medium text-text-strong-950">
                              Profile thực thi ({profileIds.length})
                            </span>
                            <div className="flex items-center gap-2">
                              <span className="text-help text-text-sub-600">Mở sẵn CDP</span>
                              <Switch
                                aria-label="Mở sẵn CDP cho profile"
                                checked={ensureCdp}
                                onChange={setEnsureCdp}
                              />
                            </div>
                          </div>
                          <div className="flex flex-wrap items-center gap-1.5">
                            {profileIds.length === 0 ? (
                              <span className="text-help text-text-soft-400">
                                Chưa chọn profile (script sẽ dùng mặc định trong config nếu có).
                              </span>
                            ) : (
                              profileIds.map((pid) => {
                                const prof = profiles.find((p) => p.id === pid);
                                return (
                                  <Badge key={pid} color="gray" size="medium" shape="pill">
                                    <span>{prof?.name ?? pid}</span>
                                    <IconButton
                                      label="Bỏ chọn profile"
                                      variant="neutral"
                                      mode="ghost"
                                      size="3xsmall"
                                      className="ml-1"
                                      icon={<DeleteIcon className="size-3" />}
                                      onClick={() =>
                                        setProfileIds((prev) => prev.filter((id) => id !== pid))
                                      }
                                    />
                                  </Badge>
                                );
                              })
                            )}
                          </div>
                          <div className="flex items-center gap-2">
                            <div className="min-w-0 flex-1">
                              <Select
                                size="xsmall"
                                isSearchable
                                placeholder="Chọn profile để thêm..."
                                searchPlaceholder="Tìm profile..."
                                value={addProfileId}
                                onChange={(val) => {
                                  setAddProfileId("");
                                  if (val && !profileIds.includes(val)) {
                                    setProfileIds((prev) => [...prev, val]);
                                  }
                                }}
                                options={profileOptions}
                              />
                            </div>
                            <Button
                              variant="neutral"
                              mode="stroke"
                              size="xsmall"
                              onClick={() => setProfileIds(profiles.map((p) => p.id))}
                              disabled={profiles.length === 0}
                            >
                              Chọn hết
                            </Button>
                            <Button
                              variant="neutral"
                              mode="ghost"
                              size="xsmall"
                              onClick={() => setProfileIds([])}
                              disabled={profileIds.length === 0}
                            >
                              Bỏ hết
                            </Button>
                          </div>
                        </div>
                      )}

                      {/* Dynamic args */}
                      {selectedAction && selectedAction.args.length > 0 && (
                        <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
                          {selectedAction.args.map((arg) => {
                            const val = argValues[arg.name] ?? arg.default_value ?? "";
                            if (arg.kind === "boolean") {
                              const checked = ["true", "1", "yes", "on"].includes(
                                val.toLowerCase(),
                              );
                              return (
                                <div
                                  key={arg.name}
                                  className="flex items-center justify-between gap-3 rounded-control border border-stroke-soft-200 px-3 py-2"
                                >
                                  <div className="min-w-0">
                                    <div className="text-ui text-text-strong-950">{arg.label}</div>
                                    {arg.help && (
                                      <div className="text-micro text-text-soft-400">
                                        {arg.help}
                                      </div>
                                    )}
                                  </div>
                                  <Switch
                                    aria-label={arg.label}
                                    checked={checked}
                                    onChange={(on) =>
                                      setArgValues((prev) => ({
                                        ...prev,
                                        [arg.name]: on ? "true" : "false",
                                      }))
                                    }
                                  />
                                </div>
                              );
                            }
                            if (arg.kind === "select") {
                              return (
                                <Select
                                  key={arg.name}
                                  label={arg.label}
                                  hint={arg.help || undefined}
                                  size="xsmall"
                                  value={val}
                                  onChange={(v) =>
                                    setArgValues((prev) => ({ ...prev, [arg.name]: v }))
                                  }
                                  options={arg.options.map((opt) => ({
                                    value: opt,
                                    label: opt,
                                  }))}
                                />
                              );
                            }
                            if (arg.kind === "textarea") {
                              return (
                                <div key={arg.name} className="md:col-span-2">
                                  <Textarea
                                    label={arg.required ? `${arg.label} *` : arg.label}
                                    placeholder={arg.placeholder}
                                    value={val}
                                    rows={3}
                                    onChange={(e) =>
                                      setArgValues((prev) => ({
                                        ...prev,
                                        [arg.name]: e.target.value,
                                      }))
                                    }
                                  />
                                </div>
                              );
                            }
                            if (arg.kind === "file" || arg.kind === "folder") {
                              return (
                                <div
                                  key={arg.name}
                                  className="flex items-end gap-2 md:col-span-2"
                                >
                                  <div className="min-w-0 flex-1">
                                    <Input
                                      inputSize="xsmall"
                                      className="mono"
                                      label={arg.required ? `${arg.label} *` : arg.label}
                                      placeholder={arg.placeholder}
                                      hint={arg.help || undefined}
                                      value={val}
                                      onChange={(e) =>
                                        setArgValues((prev) => ({
                                          ...prev,
                                          [arg.name]: e.target.value,
                                        }))
                                      }
                                    />
                                  </div>
                                  <Button
                                    variant="neutral"
                                    mode="stroke"
                                    size="xsmall"
                                    onClick={() => void handlePickArgPath(arg)}
                                  >
                                    Chọn...
                                  </Button>
                                </div>
                              );
                            }
                            return (
                              <Input
                                key={arg.name}
                                inputSize="xsmall"
                                label={arg.required ? `${arg.label} *` : arg.label}
                                type={arg.kind === "number" ? "number" : "text"}
                                placeholder={arg.placeholder}
                                hint={arg.help || undefined}
                                value={val}
                                onChange={(e) =>
                                  setArgValues((prev) => ({
                                    ...prev,
                                    [arg.name]: e.target.value,
                                  }))
                                }
                              />
                            );
                          })}
                        </div>
                      )}

                      <Input
                        inputSize="xsmall"
                        className="mono"
                        label="Tham số CLI bổ sung (tùy chọn)"
                        placeholder='--dry-run --limit 5'
                        value={extraArgs}
                        onChange={(e) => setExtraArgs(e.target.value)}
                      />

                      <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
                        <div className="flex items-center gap-2">
                          <Button
                            variant="primary"
                            mode="filled"
                            size="small"
                            isLoading={launching}
                            leftIcon={<PlayIcon className="size-3.5" />}
                            onClick={() => void handleRun()}
                          >
                            Chạy ngay
                          </Button>
                          {runningForSelected.length > 0 && (
                            <Button
                              variant="error"
                              mode="stroke"
                              size="small"
                              leftIcon={<StopIcon className="size-3.5" />}
                              onClick={() =>
                                void Promise.all(
                                  runningForSelected.map((r) => handleStopRun(r.run_id)),
                                )
                              }
                            >
                              Dừng ({runningForSelected.length})
                            </Button>
                          )}
                        </div>
                        <Button
                          variant="neutral"
                          mode="stroke"
                          size="small"
                          leftIcon={<ClockIcon className="size-3.5" />}
                          disabled={!selectedAction}
                          onClick={() => {
                            if (!selectedPlugin || !selectedAction) return;
                            setScheduleModal({
                              editing: null,
                              plugin: selectedPlugin,
                              actionId: selectedAction.id,
                              profileIds,
                              args: argValues,
                              extraArgs,
                              ensureCdp,
                            });
                          }}
                        >
                          Đặt lịch
                        </Button>
                      </div>
                    </Card>

                    {/* Console log */}
                    <Card padding="md" className="flex flex-col gap-2.5">
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <div className="flex flex-wrap items-center gap-2">
                          <h3 className="m-0 text-ui font-medium text-text-strong-950">
                            Console log trực tiếp
                          </h3>
                          {activeRun && (
                            <>
                              <Badge
                                color={statusBadgeMeta(activeRun.status).color}
                                size="small"
                                shape="pill"
                                dot={activeRun.status === "running"}
                              >
                                {statusBadgeMeta(activeRun.status).label}
                              </Badge>
                              <span className="text-micro text-text-soft-400">
                                {activeRun.action_label}
                                {activeRun.profile_name ? ` · ${activeRun.profile_name}` : ""}
                                {" · "}
                                {formatDuration(activeRun.started_at_ms, activeRun.finished_at_ms)}
                              </span>
                            </>
                          )}
                        </div>
                        <div className="flex items-center gap-1.5">
                          {activeRun?.status === "running" && (
                            <Button
                              variant="error"
                              mode="ghost"
                              size="3xsmall"
                              onClick={() => void handleStopRun(activeRun.run_id)}
                            >
                              Dừng
                            </Button>
                          )}
                          <CopyButton onCopy={() => { void clip.write(logText); }} label="Sao chép log" />
                        </div>
                      </div>
                      <div className="max-h-[300px] min-h-[140px] overflow-auto rounded-control border border-stroke-soft-200 bg-bg-weak-50 p-3 font-mono text-micro leading-relaxed">
                        {!activeRun || activeRun.logs.length === 0 ? (
                          <span className="text-text-soft-400">
                            Chưa có log. Bấm “Chạy ngay” để xem output theo thời gian thực.
                          </span>
                        ) : (
                          activeRun.logs.map((line, idx) => (
                            <div
                              key={idx}
                              className={cn(
                                "whitespace-pre-wrap break-words",
                                line.stream === "stderr"
                                  ? "text-error-base"
                                  : line.stream === "system"
                                    ? "text-primary-base"
                                    : "text-text-strong-950",
                              )}
                            >
                              <span className="mr-2 select-none text-text-soft-400">
                                {formatTime(line.ts_ms)}
                              </span>
                              {line.line}
                            </div>
                          ))
                        )}
                        <div ref={logEndRef} />
                      </div>
                    </Card>
                  </>
                )}
              </div>
            </div>
          )}

          {tab === "schedules" && (
            <div className="flex flex-col gap-3">
              {schedules.length === 0 ? (
                <Card padding="md">
                  <EmptyState
                    icon={<ClockIcon />}
                    title="Chưa có lịch chạy tự động"
                    hint="Vào tab Plugins, chọn hành động và bấm “Đặt lịch”."
                    action={{
                      label: "Về tab Plugins",
                      onClick: () => setTab("plugins"),
                    }}
                  />
                </Card>
              ) : (
                schedules.map((s) => {
                  const p = plugins.find((x) => x.id === s.plugin_id);
                  const a = p?.actions.find((x) => x.id === s.action_id);
                  const cadence =
                    s.kind === "daily"
                      ? `Hàng ngày lúc ${s.daily_time ?? "09:00"}`
                      : `Mỗi ${s.interval_minutes ?? 60} phút`;
                  return (
                    <Card key={s.id} padding="md" className="flex flex-wrap items-center justify-between gap-3">
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="text-ui font-medium text-text-strong-950">
                            {s.name}
                          </span>
                          <Badge color="information" size="small">
                            {cadence}
                          </Badge>
                          {s.last_status && (
                            <Badge color={statusBadgeMeta(s.last_status).color} size="small">
                              Lần cuối: {statusBadgeMeta(s.last_status).label}
                            </Badge>
                          )}
                        </div>
                        <p className="m-0 mt-1 text-help text-text-soft-400">
                          {p?.name ?? s.plugin_id} → {a?.label ?? s.action_id}
                          {s.profile_ids.length > 0 ? ` · ${s.profile_ids.length} profile` : ""}
                          {" · Kế tiếp: "}
                          {formatTime(s.next_run_at_ms)}
                        </p>
                      </div>
                      <div className="flex items-center gap-2">
                        <Switch
                          aria-label={`Bật lịch ${s.name}`}
                          checked={s.enabled}
                          onChange={(on) =>
                            void pluginScheduleToggle(s.id, on)
                              .then(() => refresh())
                              .catch((e) =>
                                toast.fail({ title: "Không cập nhật được lịch", detail: e }),
                              )
                          }
                        />
                        <Button
                          variant="neutral"
                          mode="stroke"
                          size="xsmall"
                          leftIcon={<PlayIcon className="size-3.5" />}
                          onClick={() =>
                            void pluginRun({
                              plugin_id: s.plugin_id,
                              action_id: s.action_id,
                              profile_ids: s.profile_ids,
                              args: s.args,
                              extra_args: s.extra_args,
                              ensure_cdp: s.ensure_cdp,
                            })
                              .then((created) => {
                                for (const rec of created) upsertRun(rec);
                                if (created[0]) {
                                  selectPlugin(s.plugin_id);
                                  setActiveRun(created[0].run_id);
                                  setTab("plugins");
                                }
                                toast.ok(`Đã chạy ngay lịch “${s.name}”.`);
                              })
                              .catch((e) =>
                                toast.fail({ title: "Không chạy được lịch", detail: e }),
                              )
                          }
                        >
                          Chạy ngay
                        </Button>
                        <Button
                          variant="neutral"
                          mode="ghost"
                          size="xsmall"
                          onClick={() => {
                            if (!p) {
                              toast.fail({ title: "Không tìm thấy plugin của lịch này." });
                              return;
                            }
                            setScheduleModal({
                              editing: s,
                              plugin: p,
                              actionId: s.action_id,
                              profileIds: s.profile_ids,
                              args: s.args,
                              extraArgs: s.extra_args,
                              ensureCdp: s.ensure_cdp,
                            });
                          }}
                        >
                          Sửa
                        </Button>
                        <IconButton
                          label="Xóa lịch"
                          variant="neutral"
                          mode="ghost"
                          size="xsmall"
                          icon={<DeleteIcon className="size-3.5" />}
                          onClick={() =>
                            void pluginScheduleDelete(s.id)
                              .then(() => refresh())
                              .catch((e) => toast.fail({ title: "Xóa lịch thất bại", detail: e }))
                          }
                        />
                      </div>
                    </Card>
                  );
                })
              )}
            </div>
          )}

          {tab === "history" && (
            <div className="flex flex-col gap-3">
              <div className="flex items-center justify-end">
                <Button
                  variant="neutral"
                  mode="stroke"
                  size="xsmall"
                  leftIcon={<DeleteIcon className="size-3.5" />}
                  disabled={runs.filter((r) => r.status !== "running").length === 0}
                  onClick={() => void handleClearHistory()}
                >
                  Xóa lịch sử
                </Button>
              </div>
              {runs.length === 0 ? (
                <Card padding="md">
                  <EmptyState
                    icon={<NavAutomationIcon />}
                    title="Chưa có lịch sử chạy"
                    hint="Mỗi lần chạy plugin thủ công hoặc theo lịch sẽ được ghi lại tại đây."
                  />
                </Card>
              ) : (
                <Card padding="none" className="overflow-hidden">
                  <div className="overflow-x-auto">
                    <table className="w-full min-w-[720px] border-collapse text-left text-ui">
                      <thead>
                        <tr className="whitespace-nowrap border-b border-stroke-soft-200 bg-bg-weak-50 text-section-label text-text-soft-400">
                          <th className="px-3.5 py-2.5 font-medium">Trạng thái</th>
                          <th className="px-3 py-2.5 font-medium">Plugin / Action</th>
                          <th className="px-3 py-2.5 font-medium">Profile</th>
                          <th className="px-3 py-2.5 font-medium">Nguồn</th>
                          <th className="px-3 py-2.5 font-medium">Bắt đầu</th>
                          <th className="px-3 py-2.5 font-medium">Thời lượng</th>
                          <th className="px-3.5 py-2.5 text-right font-medium">Thao tác</th>
                        </tr>
                      </thead>
                      <tbody>
                        {runs.map((r: PluginRunRecord) => {
                          const st = statusBadgeMeta(r.status);
                          return (
                            <tr
                              key={r.run_id}
                              className="border-b border-stroke-soft-200 last:border-b-0"
                            >
                              <td className="px-3.5 py-2.5">
                                <Badge
                                  color={st.color}
                                  size="small"
                                  shape="pill"
                                  dot={r.status === "running"}
                                >
                                  {st.label}
                                </Badge>
                              </td>
                              <td className="px-3 py-2.5">
                                <div className="font-medium text-text-strong-950">
                                  {r.plugin_name}
                                </div>
                                <div className="text-micro text-text-soft-400">
                                  {r.action_label}
                                </div>
                              </td>
                              <td className="px-3 py-2.5 text-help text-text-sub-600">
                                {r.profile_name ?? "—"}
                              </td>
                              <td className="px-3 py-2.5">
                                <Badge color="gray" size="small">
                                  {r.trigger === "schedule" ? "Đặt lịch" : "Thủ công"}
                                </Badge>
                              </td>
                              <td className="px-3 py-2.5 text-help text-text-soft-400">
                                {formatTime(r.started_at_ms)}
                              </td>
                              <td className="px-3 py-2.5 text-help text-text-soft-400">
                                {formatDuration(r.started_at_ms, r.finished_at_ms)}
                              </td>
                              <td className="px-3.5 py-2.5 text-right">
                                <div className="inline-flex items-center gap-1.5">
                                  <Button
                                    variant="neutral"
                                    mode="stroke"
                                    size="3xsmall"
                                    onClick={() => {
                                      selectPlugin(r.plugin_id);
                                      setActiveRun(r.run_id);
                                      setTab("plugins");
                                    }}
                                  >
                                    Xem log
                                  </Button>
                                  {r.status === "running" && (
                                    <Button
                                      variant="error"
                                      mode="ghost"
                                      size="3xsmall"
                                      onClick={() => void handleStopRun(r.run_id)}
                                    >
                                      Dừng
                                    </Button>
                                  )}
                                </div>
                              </td>
                            </tr>
                          );
                        })}
                      </tbody>
                    </table>
                  </div>
                </Card>
              )}
            </div>
          )}
        </div>
      </PageBody>

      <CreateTemplateDialog
        open={templateOpen}
        onClose={() => setTemplateOpen(false)}
        onCreated={async (p) => {
          await refresh();
          selectPlugin(p.id);
          setTab("plugins");
        }}
      />

      {scheduleModal && (
        <ScheduleDialog
          state={scheduleModal}
          onClose={() => setScheduleModal(null)}
          onSaved={async () => {
            setScheduleModal(null);
            await refresh();
            setTab("schedules");
          }}
        />
      )}

      {docModal && (
        <DialogModal
          open
          onClose={() => setDocModal(null)}
          title={docModal.title}
          hideFooter
          className="max-w-[760px]"
        >
          <pre className="m-0 max-h-[60vh] overflow-auto whitespace-pre-wrap rounded-control border border-stroke-soft-200 bg-bg-weak-50 p-4 font-mono text-micro leading-relaxed text-text-strong-950">
            {docModal.content}
          </pre>
        </DialogModal>
      )}
    </>
  );
}

function CreateTemplateDialog({
  open,
  onClose,
  onCreated,
}: {
  open: boolean;
  onClose: () => void;
  onCreated: (plugin: PluginInfo) => Promise<void>;
}) {
  const [name, setName] = useState("");
  const [runtime, setRuntime] = useState<"python" | "node">("python");
  const [busy, setBusy] = useState(false);

  const submit = async () => {
    setBusy(true);
    try {
      const created = await pluginCreateTemplate(name, runtime);
      toast.ok(`Đã tạo plugin mẫu “${created.name}”.`);
      setName("");
      onClose();
      await onCreated(created);
    } catch (e) {
      toast.fail({ title: "Tạo plugin mẫu thất bại", detail: e });
    } finally {
      setBusy(false);
    }
  };

  return (
    <DialogModal
      open={open}
      onClose={onClose}
      title="Tạo plugin mẫu"
      confirmLabel="Tạo plugin"
      onConfirm={() => void submit()}
      isLoading={busy}
      isDisabled={busy || !name.trim()}
      cancelLabel="Hủy"
      onCancel={onClose}
    >
      <div className="flex flex-col gap-3 py-3">
        <Input
          label="Tên plugin"
          inputSize="xsmall"
          placeholder="Ví dụ: Check Gmail nhanh"
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
        <Select
          label="Môi trường chạy"
          size="xsmall"
          value={runtime}
          onChange={(v) => setRuntime(v === "node" ? "node" : "python")}
          options={[
            { value: "python", label: "Python (.py)" },
            { value: "node", label: "Node.js (.js)" },
          ]}
        />
      </div>
    </DialogModal>
  );
}

function ScheduleDialog({
  state,
  onClose,
  onSaved,
}: {
  state: {
    editing: PluginSchedule | null;
    plugin: PluginInfo;
    actionId: string;
    profileIds: string[];
    args: Record<string, string>;
    extraArgs: string;
    ensureCdp: boolean;
  };
  onClose: () => void;
  onSaved: () => Promise<void>;
}) {
  const [name, setName] = useState(
    state.editing?.name ?? `${state.plugin.name} (${state.actionId})`,
  );
  const [kind, setKind] = useState<"daily" | "interval">(
    state.editing?.kind === "interval" ? "interval" : "daily",
  );
  const [dailyTime, setDailyTime] = useState(state.editing?.daily_time ?? "09:00");
  const [intervalMinutes, setIntervalMinutes] = useState(
    String(state.editing?.interval_minutes ?? 60),
  );
  const [enabled, setEnabled] = useState(state.editing?.enabled ?? true);
  const [busy, setBusy] = useState(false);

  const submit = async () => {
    setBusy(true);
    try {
      await pluginScheduleSave({
        id: state.editing?.id ?? "",
        name: name.trim(),
        enabled,
        plugin_id: state.plugin.id,
        action_id: state.actionId,
        profile_ids: state.profileIds,
        args: state.args,
        extra_args: state.extraArgs,
        ensure_cdp: state.ensureCdp,
        kind,
        interval_minutes:
          kind === "interval" ? Math.max(1, Number(intervalMinutes) || 60) : null,
        daily_time: kind === "daily" ? dailyTime.trim() : null,
        last_run_at_ms: state.editing?.last_run_at_ms ?? null,
        last_status: state.editing?.last_status ?? null,
        next_run_at_ms: null,
      });
      toast.ok("Đã lưu lịch chạy tự động.");
      await onSaved();
    } catch (e) {
      toast.fail({ title: "Lưu lịch thất bại", detail: e });
    } finally {
      setBusy(false);
    }
  };

  return (
    <DialogModal
      open
      onClose={onClose}
      title={state.editing ? "Sửa lịch chạy" : "Đặt lịch chạy tự động"}
      confirmLabel="Lưu lịch"
      onConfirm={() => void submit()}
      isLoading={busy}
      isDisabled={busy || !name.trim()}
      cancelLabel="Hủy"
      onCancel={onClose}
    >
      <div className="flex flex-col gap-3 py-3">
        <Input
          label="Tên lịch"
          inputSize="xsmall"
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
        <Select
          label="Kiểu lặp"
          size="xsmall"
          value={kind}
          onChange={(v) => setKind(v === "interval" ? "interval" : "daily")}
          options={[
            { value: "daily", label: "Hàng ngày theo giờ cố định" },
            { value: "interval", label: "Lặp lại theo số phút" },
          ]}
        />
        {kind === "daily" ? (
          <Input
            label="Giờ chạy (HH:MM)"
            inputSize="xsmall"
            placeholder="09:00"
            value={dailyTime}
            onChange={(e) => setDailyTime(e.target.value)}
          />
        ) : (
          <Input
            label="Khoảng lặp (phút)"
            inputSize="xsmall"
            type="number"
            value={intervalMinutes}
            onChange={(e) => setIntervalMinutes(e.target.value)}
          />
        )}
        <div className="flex items-center justify-between gap-2 rounded-control border border-stroke-soft-200 px-3 py-2">
          <span className="text-ui text-text-strong-950">Kích hoạt lịch ngay</span>
          <Switch aria-label="Kích hoạt lịch" checked={enabled} onChange={setEnabled} />
        </div>
      </div>
    </DialogModal>
  );
}
