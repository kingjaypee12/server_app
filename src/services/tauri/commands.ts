/**
 * The ONLY module that knows Tauri command names and raw payload shapes.
 * Everything else talks to repositories, which talk to this adapter.
 */
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";

// Raw shapes exactly as the Rust (serde) side sends them.
export interface RawService {
  id: string;
  name: string;
  installed: boolean;
  running: boolean;
  port: number;
  web_port: number | null;
  exe_path: string | null;
  data_dir: string | null;
  config_path: string;
  log_path: string;
}
/** Bytes of the SQL file handed to the database so far. */
export interface RawImportProgress {
  sent: number;
  total: number;
}
export interface RawAiModel {
  name: string;
  size: number;
  modified: string;
  parameters: string;
  quantization: string;
}
export interface RawPullProgress {
  status: string;
  completed: number | null;
  total: number | null;
}
export interface RawBackup {
  file: string;
  database: string;
  size: number;
  created: number;
}
export interface RawPackage {
  id: string;
  name: string;
  version: string;
  url: string;
  sha256: string | null;
  exe: string;
  installed: boolean;
}
export interface RawPaths {
  root: string;
  packages: string;
  data: string;
  conf: string;
  logs: string;
  certs: string;
  www: string;
}
export interface RawDetection {
  kind: RawSite["kind"];
  reason: string;
  has_dist: boolean;
}
/** Progress while Composer / npm create a project: a new stage, or one line of their output. */
export type RawScaffoldEvent =
  | { event: "stage"; label: string }
  | { event: "line"; text: string };
/** Stages reported while a package installs. `total` is null when the server sends no length. */
export type RawInstallEvent =
  | { event: "downloading"; received: number; total: number | null }
  | { event: "verifying" }
  | { event: "extracting" }
  | { event: "done" };
export interface RawSite {
  domain: string;
  kind: "laravel" | "static" | "spa" | "proxy" | "php";
  path: string;
  port: number | null;
  php?: string | null;
  dev_command?: string | null;
}

/** True when running inside the Tauri desktop shell (false in a plain browser). */
export const isTauri = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** Backend errors arrive as plain strings; normalise anything else into text too. */
export function toMessage(error: unknown): string {
  if (typeof error === "string") return error;
  // in a plain browser every backend call fails with a message about "invoke" that helps nobody
  if (!isTauri() && error instanceof TypeError && error.message.includes("invoke")) return "This works only in the ServerApp desktop app, not in a browser preview.";
  if (error instanceof Error) return error.message;
  return "Something went wrong.";
}

export const commands = {
  listServices: () => invoke<RawService[]>("list_services"),
  startService: (id: string) => invoke<void>("start_service", { id }),
  stopService: (id: string) => invoke<void>("stop_service", { id }),
  listPackages: () => invoke<RawPackage[]>("list_packages"),
  listSites: () => invoke<RawSite[]>("list_sites"),
  installPackage: (id: string, onEvent: (e: RawInstallEvent) => void) => {
    const channel = new Channel<RawInstallEvent>();
    channel.onmessage = onEvent;
    return invoke<void>("install_package", { id, onEvent: channel });
  },
  listDatabases: () => invoke<string[]>("list_databases"),
  runQuery: (engine: string, database: string, sql: string) =>
    invoke<RawQueryResult>("run_query", { engine, database, sql }),
  exportQuery: (engine: string, database: string, sql: string, format: string, dest: string) =>
    invoke<number>("export_query", { engine, database, sql, format, dest }),
  databaseSchema: (engine: string, database: string) =>
    invoke<{ name: string; columns: { name: string; type: string }[] }[]>("database_schema", { engine, database }),
  sqlIsReadOnly: (sql: string) => invoke<boolean>("sql_is_read_only", { sql }),
  aiAgentChat: (engine: string, database: string, model: string, messages: { role: string; content: string }[]) =>
    invoke<{ content: string; steps: { tool: string; input: string; summary: string; error: boolean }[] }>("ai_agent_chat", { engine, database, model, messages }),
  aiDiagnoseChat: (model: string, messages: { role: string; content: string }[]) =>
    invoke<{
      content: string;
      steps: { tool: string; input: string; summary: string; error: boolean }[];
      actions: ({ kind: "start_service" | "restart_service"; id: string; name: string; reason: string } | { kind: "start_dev_server"; domain: string; reason: string } | { kind: "edit_file"; path: string; find: string; replace: string; reason: string })[];
    }>("ai_diagnose_chat", { model, messages }),
  applyAiFileEdit: (path: string, find: string, replace: string) => invoke<string>("apply_ai_file_edit", { path, find, replace }),
  aiChat: (model: string, messages: { role: string; content: string }[]) =>
    invoke<string>("ai_chat", { model, messages }),
  getStorage: () =>
    invoke<{ key: string; label: string; description: string; path: string; default_path: string; is_default: boolean; exists: boolean; size_bytes: number }[]>("get_storage"),
  moveStorage: (key: string, dest: string, onProgress: (p: { phase: string; copied_bytes: number; total_bytes: number }) => void) => {
    const channel = new Channel<{ phase: string; copied_bytes: number; total_bytes: number }>();
    channel.onmessage = onProgress;
    return invoke<{ old_removed: boolean }>("move_storage", { key, dest, onEvent: channel });
  },
  restartApp: () => invoke<void>("restart_app"),
  databaseSizes: () => invoke<Record<string, number>>("database_sizes"),
  pgDatabaseSizes: () => invoke<Record<string, number>>("pg_database_sizes"),
  createDatabase: (name: string) => invoke<void>("create_database", { name }),
  listPgDatabases: () => invoke<string[]>("list_pg_databases"),
  createPgDatabase: (name: string) => invoke<void>("create_pg_database", { name }),
  teamChat: (provider: string, model: string, messages: { role: string; content: string }[]) =>
    invoke<string>("team_chat", { provider, model, messages }),
  teamKeyIsSet: () => invoke<boolean>("team_key_is_set"),
  teamSetKey: (key: string) => invoke<void>("team_set_key", { key }),
  teamListFolder: (path: string) => invoke<string>("team_list_folder", { path }),
  teamListDir: (root: string, path: string) => invoke<string>("team_list_dir", { root, path }),
  teamReadFile: (root: string, path: string) => invoke<string>("team_read_file", { root, path }),
  teamWriteFile: (root: string, path: string, content: string) => invoke<string>("team_write_file", { root, path, content }),
  teamRunCmd: (root: string, command: string) => invoke<string>("team_run_cmd", { root, command }),
  teamHttpProbe: (url: string, method: string) => invoke<string>("team_http_probe", { url, method }),
  townLoad: (town: string) => invoke<unknown>("town_load", { town }),
  townAddMessage: (agent: string, sender: string, text: string) => invoke<void>("town_add_message", { agent, sender, text }),
  townSaveAgent: (agent: string, history: unknown) => invoke<void>("town_save_agent", { agent, history }),
  townClearChat: (agent: string) => invoke<void>("town_clear_chat", { agent }),
  townSaveTask: (id: string, status: string, data: unknown) => invoke<void>("town_save_task", { id, status, data }),
  townAddMemory: (agent: string, task: string, summary: string) => invoke<void>("town_add_memory", { agent, task, summary }),
  townAddEvent: (agent: string, kind: string, detail: string) => invoke<void>("town_add_event", { agent, kind, detail }),
  listAiModels: () => invoke<RawAiModel[]>("list_ai_models"),
  pullAiModel: (name: string, onProgress: (p: RawPullProgress) => void) => {
    const channel = new Channel<RawPullProgress>();
    channel.onmessage = onProgress;
    return invoke<void>("pull_ai_model", { name, onEvent: channel });
  },
  deleteAiModel: (name: string) => invoke<void>("delete_ai_model", { name }),
  listBackups: () => invoke<RawBackup[]>("list_backups"),
  createBackup: (database: string) => invoke<string>("create_backup", { database }),
  restoreBackup: (file: string, database: string, onProgress: (p: RawImportProgress) => void) => {
    const channel = new Channel<RawImportProgress>();
    channel.onmessage = onProgress;
    return invoke<void>("restore_backup", { file, database, onEvent: channel });
  },
  importSqlFile: (path: string, database: string, onProgress: (p: RawImportProgress) => void) => {
    const channel = new Channel<RawImportProgress>();
    channel.onmessage = onProgress;
    return invoke<void>("import_sql_file", { path, database, onEvent: channel });
  },
  deleteBackup: (file: string) => invoke<void>("delete_backup", { file }),
  setCloseToTray: (enabled: boolean) => invoke<void>("set_close_to_tray", { enabled }),
  getPaths: () => invoke<RawPaths>("get_paths"),
  createProject: (kind: "laravel" | "vue" | "wordpress", target: string, php: string | null, onEvent: (e: RawScaffoldEvent) => void) => {
    const channel = new Channel<RawScaffoldEvent>();
    channel.onmessage = onEvent;
    return invoke<void>("create_project", { kind, target, php, onEvent: channel });
  },
  setSitePhp: (domain: string, php: string | null) => invoke<RawSite[]>("set_site_php", { domain, php }),
  addSite: (site: RawSite) => invoke<RawSite[]>("add_site", { site }),
  updateSite: (oldDomain: string, site: RawSite) => invoke<RawSite[]>("update_site", { oldDomain, site }),
  removeSite: (domain: string) => invoke<RawSite[]>("remove_site", { domain }),
  detectProject: (path: string) => invoke<RawDetection>("detect_project", { path }),
  trustHttps: () => invoke<void>("trust_https"),
  openTerminal: (domain: string) => invoke<void>("open_terminal", { domain }),
  siteLog: (domain: string, source: "access" | "laravel" | "wordpress") =>
    invoke<{ text: string; path: string | null }>("site_log", { domain, source }),
  terminalOpen: (
    domain: string | null, cols: number, rows: number,
    onEvent: (e: { kind: "data"; text: string } | { kind: "exit" }) => void,
  ) => {
    const channel = new Channel<{ kind: "data"; text: string } | { kind: "exit" }>();
    channel.onmessage = onEvent;
    return invoke<number>("terminal_open", { domain, cols, rows, onEvent: channel });
  },
  terminalWrite: (id: number, data: string) => invoke<void>("terminal_write", { id, data }),
  terminalResize: (id: number, cols: number, rows: number) => invoke<void>("terminal_resize", { id, cols, rows }),
  terminalClose: (id: number) => invoke<void>("terminal_close", { id }),
  uninstallPackage: (id: string) => invoke<void>("uninstall_package", { id }),
  serviceLogs: (id: string) => invoke<string>("service_logs", { id }),
};

/**
 * Run `callback` whenever the backend reports a service change.
 * Returns a function that removes the listener (a no-op outside Tauri).
 */
export async function onServicesChanged(callback: () => void): Promise<() => void> {
  if (!isTauri()) return () => {};
  return listen("service-status-changed", callback);
}

export async function appVersion(): Promise<string | undefined> {
  if (!isTauri()) return undefined;
  const { getVersion } = await import("@tauri-apps/api/app");
  return getVersion();
}

/** Native folder picker. Returns undefined when cancelled or outside Tauri. */
export async function pickFolder(): Promise<string | undefined> {
  if (!isTauri()) return undefined;
  const { open } = await import("@tauri-apps/plugin-dialog");
  const picked = await open({ directory: true, multiple: false });
  return typeof picked === "string" ? picked : undefined;
}

export interface RawQueryResult {
  columns: string[];
  rows: (string | null)[][];
  total_rows: number;
  truncated: boolean;
  message: string | null;
  elapsed_ms: number;
}

/** Ask where to save an export. Undefined if cancelled or when not running inside Tauri. */
export async function pickExportFile(format: "csv" | "xlsx", defaultName: string): Promise<string | undefined> {
  if (!isTauri()) return undefined;
  const { save } = await import("@tauri-apps/plugin-dialog");
  const picked = await save({
    defaultPath: `${defaultName}.${format}`,
    filters: [format === "csv" ? { name: "CSV", extensions: ["csv"] } : { name: "Excel workbook", extensions: ["xlsx"] }],
  });
  return picked ?? undefined;
}

/** Let the user choose a SQL dump file from anywhere on disk. */
export async function pickSqlFile(): Promise<string | undefined> {
  if (!isTauri()) return undefined;
  const { open } = await import("@tauri-apps/plugin-dialog");
  const picked = await open({
    multiple: false,
    directory: false,
    filters: [{ name: "SQL dump", extensions: ["sql"] }],
  });
  return typeof picked === "string" ? picked : undefined;
}

/** Show a file or folder in Windows Explorer. */
export async function revealPath(path: string): Promise<void> {
  if (isTauri()) await revealItemInDir(path);
}

/** Open a URL in the user's default browser (falls back to a new tab outside Tauri). */
export async function openExternal(url: string): Promise<void> {
  if (isTauri()) {
    await openUrl(url);
  } else {
    window.open(url, "_blank", "noopener");
  }
}
