import type { InstallProgress, ServiceSummary } from "../../types/service";
import type { SiteSummary } from "../../types/site";

/** What the stores need from a data source. A `tauri` and a `mock` implementation exist. */
export interface ServiceRepository {
  list(): Promise<ServiceSummary[]>;
  /** Calls back when the backend says service state changed. Returns an unsubscribe function. */
  subscribe(callback: () => void): Promise<() => void>;
  start(id: string): Promise<void>;
  stop(id: string): Promise<void>;
  install(id: string, onProgress: (p: InstallProgress) => void): Promise<void>;
  uninstall(id: string): Promise<void>;
  logs(id: string): Promise<string>;
  /** Show a file or folder in the system file manager. */
  reveal(path: string): Promise<void>;
}

/** What the wizard sends. Kept separate from SiteSummary: it is input, not display state. */
export interface NewSite {
  domain: string;
  type: "laravel" | "static" | "spa" | "proxy" | "php";
  rootPath: string;
  port?: number;
  /** PHP service id for Laravel sites. */
  php?: string;
  /** Command that starts the dev server (dev-server sites only). */
  devCommand?: string;
}

export interface Detection {
  type: NewSite["type"];
  reason: string;
  hasDist: boolean;
}

export type ScaffoldProgress = { kind: "stage"; label: string } | { kind: "line"; text: string };

export type SiteLogSource = "access" | "laravel" | "wordpress";

export interface SiteRepository {
  /** Create a brand-new project in `target` (must not exist yet). Streams progress; rejects with the reason. */
  scaffold(kind: "laravel" | "vue" | "wordpress", target: string, php: string | undefined, onProgress: (p: ScaffoldProgress) => void): Promise<void>;
  list(): Promise<SiteSummary[]>;
  add(site: NewSite): Promise<void>;
  /** Change an existing site (it may get a new domain). Rejects with the reason. */
  update(oldDomain: string, site: NewSite): Promise<void>;
  remove(domain: string): Promise<void>;
  /** Pick the PHP version a Laravel site uses (undefined = default). Reloads Caddy; no admin prompt. */
  setPhp(domain: string, php: string | undefined): Promise<void>;
  detect(path: string): Promise<Detection>;
  pickFolder(): Promise<string | undefined>;
  /** Trust Caddy's local certificate authority so https://*.test has no browser warning. */
  trustHttps(): Promise<void>;
  /** End of one of the site's logs: what the web server served (`access`) or the Laravel app's own log. */
  log(domain: string, source: SiteLogSource): Promise<{ text: string; path?: string }>;
  /** Open a terminal window in the site's project folder. */
  openTerminal(domain: string): Promise<void>;
}

export interface DatabaseRepository {
  /** User databases only (system schemas are hidden by the backend). Rejects if MariaDB is not running. */
  list(): Promise<string[]>;
  create(name: string): Promise<void>;
  /** Bytes on disk per MariaDB database (data + indexes). A database with no tables may be missing: treat as 0. */
  sizes(): Promise<Record<string, number>>;
  /** .sql dumps in ServerApp's backups folder, newest first. */
  listBackups(): Promise<DatabaseBackup[]>;
  /** Dump one database. Resolves to the new backup's file name. */
  backup(database: string): Promise<string>;
  /** Load a backup into a database (created if missing). Same-named tables are replaced. */
  restore(file: string, database: string, onProgress: (p: ImportProgress) => void): Promise<void>;
  /** Load a .sql file from anywhere on disk into a database (created if missing). */
  importFile(path: string, database: string, onProgress: (p: ImportProgress) => void): Promise<void>;
  removeBackup(file: string): Promise<void>;
  pickSqlFile(): Promise<string | undefined>;
  /** PostgreSQL user databases (system and template databases hidden). */
  listPostgres(): Promise<string[]>;
  postgresSizes(): Promise<Record<string, number>>;
  createPostgres(name: string): Promise<void>;
}

export interface AiModel {
  name: string;
  sizeBytes: number;
  parameters: string;
  quantization: string;
}

/** Progress of a model download. Sizes are undefined for steps that have no byte count. */
export interface AiPullProgress {
  status: string;
  completedBytes?: number;
  totalBytes?: number;
}

export type SqlEngine = "mariadb" | "postgresql";

export interface QueryResult {
  columns: string[];
  /** null is SQL NULL. */
  rows: (string | null)[][];
  /** Rows the query produced; may be more than `rows.length` (the display is capped). */
  totalRows: number;
  truncated: boolean;
  /** For statements without a result set, e.g. "3 rows affected". */
  message?: string;
  elapsedMs: number;
}

export interface SchemaTable {
  name: string;
  columns: { name: string; type: string }[];
}

export type ExportFormat = "csv" | "xlsx";

export interface QueryRepository {
  run(engine: SqlEngine, database: string, sql: string): Promise<QueryResult>;
  /** Re-runs the query and writes every row to `dest`. Resolves to the row count. */
  export(engine: SqlEngine, database: string, sql: string, format: ExportFormat, dest: string): Promise<number>;
  schema(engine: SqlEngine, database: string): Promise<SchemaTable[]>;
  /** True when the SQL only reads data. Anything else needs confirmation. */
  isReadOnly(sql: string): Promise<boolean>;
  /** Save dialog; undefined if cancelled or unavailable. */
  pickExportFile(format: ExportFormat, defaultName: string): Promise<string | undefined>;
}

export interface ChatMessage {
  role: "system" | "user" | "assistant";
  content: string;
}

/** One read-only tool call the assistant made while answering. */
export interface AgentStep {
  tool: "run_select" | "describe_table" | "list_services" | "service_logs" | "list_sites" | "check_site" | "site_log" | "check_port" | "read_config" | string;
  /** The SQL (run_select), table name (describe_table), or what was looked at (diagnostic tools). */
  input: string;
  /** "3 rows", or the error text. */
  summary: string;
  error: boolean;
}

/** A fix the assistant proposed. Nothing has been done: the user confirms each one. */
export type AgentAction =
  | { kind: "start_service" | "restart_service"; id: string; name: string; reason: string }
  | { kind: "start_dev_server"; domain: string; reason: string }
  | { kind: "edit_file"; path: string; find: string; replace: string; reason: string };

export interface AgentReply {
  content: string;
  steps: AgentStep[];
  /** Absent on replies from the SQL assistant. */
  actions?: AgentAction[];
}

export interface AiRepository {
  /** Rejects if Ollama is not running. */
  models(): Promise<AiModel[]>;
  /** The model answers by running read-only queries on the database itself (limited rows, short timeout). */
  agentChat(engine: SqlEngine, database: string, model: string, messages: ChatMessage[]): Promise<AgentReply>;
  /** The model troubleshoots the app itself: it reads service state, site checks, logs, ports and configs (read-only). */
  diagnoseChat(model: string, messages: ChatMessage[]): Promise<AgentReply>;
  /** Apply an edit the assistant proposed and the user confirmed. Resolves to the backup file's path. */
  applyFileEdit(path: string, find: string, replace: string): Promise<string>;
  /** One complete reply from a model. */
  chat(model: string, messages: ChatMessage[]): Promise<string>;
  pull(name: string, onProgress: (p: AiPullProgress) => void): Promise<void>;
  remove(name: string): Promise<void>;
}

/** How much of the SQL file has been fed to the database. */
export interface ImportProgress {
  sentBytes: number;
  totalBytes: number;
}

export interface DatabaseBackup {
  file: string;
  database: string;
  sizeBytes: number;
  /** Unix seconds (UTC). */
  createdAt: number;
}

export interface RuntimePaths {
  root: string;
  packages: string;
  data: string;
  config: string;
  logs: string;
  certificates: string;
  sandbox: string;
}

/** A folder the user can move to another drive (Ollama models, database data, downloaded programs). */
export interface StorageLocation {
  key: "ollama" | "mariadb" | "postgresql" | "packages";
  label: string;
  description: string;
  path: string;
  defaultPath: string;
  isDefault: boolean;
  exists: boolean;
  sizeBytes: number;
}

export interface MoveProgress {
  phase: "copying" | "finishing";
  copiedBytes: number;
  totalBytes: number;
}

export interface StorageRepository {
  list(): Promise<StorageLocation[]>;
  /**
   * Stops the services that use the folder, moves it (rename on the same drive, copy and verify across
   * drives), then deletes the old copy. The app must be restarted afterwards.
   * `oldRemoved` is false when the old folder could not be fully deleted.
   */
  move(key: StorageLocation["key"], dest: string, onProgress: (p: MoveProgress) => void): Promise<{ oldRemoved: boolean }>;
  restart(): Promise<void>;
}

export interface SystemRepository {
  paths(): Promise<RuntimePaths>;
  version(): Promise<string | undefined>;
  /** Hide to the system tray on close (services keep running) instead of quitting. */
  setCloseToTray(enabled: boolean): Promise<void>;
}

export type TerminalEvent = { kind: "data"; text: string } | { kind: "exit" };

/** Built-in terminal sessions (a shell running in a pseudo-terminal in the backend). */
export interface TerminalRepository {
  /** Start a shell in the site's folder (or the home folder when no domain). Returns the session id. */
  open(domain: string | undefined, cols: number, rows: number, onEvent: (e: TerminalEvent) => void): Promise<number>;
  write(id: number, data: string): Promise<void>;
  resize(id: number, cols: number, rows: number): Promise<void>;
  close(id: number): Promise<void>;
}

export interface Repositories {
  /** "mock" is only used outside Tauri (plain browser) so the UI can be developed visually. */
  source: "tauri" | "mock";
  services: ServiceRepository;
  sites: SiteRepository;
  databases: DatabaseRepository;
  query: QueryRepository;
  storage: StorageRepository;
  ai: AiRepository;
  terminal: TerminalRepository;
  system: SystemRepository;
}
