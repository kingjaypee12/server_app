import { appVersion, commands, onServicesChanged, pickExportFile, pickFolder, pickSqlFile, revealPath } from "../tauri/commands";
import type { RawSite } from "../tauri/commands";
import type { ServiceSummary } from "../../types/service";
import type { SiteSummary, SiteType } from "../../types/site";
import type { NewSite, Repositories, StorageLocation } from "./types";

/** Short purpose text per service. The backend only reports state, not descriptions. */
const DESCRIPTIONS: Record<string, string> = {
  caddy: "Web server and reverse proxy",
  php: "PHP FastCGI runtime",
  php83: "PHP FastCGI runtime",
  php85: "PHP FastCGI runtime",
  mariadb: "Relational database",
  redis: "In-memory cache",
  nginx: "Alternative web server",
  apache: "Alternative web server",
  postgresql: "Relational database",
  ollama: "Local AI models",
  mailpit: "Catches outgoing mail",
};

function siteType(kind: RawSite["kind"]): SiteType {
  return kind === "laravel" || kind === "static" || kind === "spa" || kind === "proxy" || kind === "php"
    ? kind
    : "unknown";
}

function toRawSite(site: NewSite): RawSite {
  return {
    domain: site.domain,
    kind: site.type,
    path: site.rootPath,
    port: site.port ?? null,
    php: site.php ?? null,
    dev_command: site.devCommand?.trim() || null,
  };
}

export const tauriRepositories: Repositories = {
  source: "tauri",

  services: {
    async list(): Promise<ServiceSummary[]> {
      const [services, packages] = await Promise.all([
        commands.listServices(),
        commands.listPackages(),
      ]);
      return services.map((s) => {
        // Service ids match catalog package ids (caddy, php, mariadb, redis).
        const pkg = packages.find((p) => p.id === s.id);
        return {
          id: s.id,
          name: s.name,
          description: DESCRIPTIONS[s.id] ?? "Local service",
          // The backend reports installed/running only; "stopped" means installed but not running.
          status: !s.installed ? "not_installed" : s.running ? "running" : "stopped",
          installedVersions: s.installed && pkg ? [pkg.version] : [],
          activeVersion: s.installed ? pkg?.version : undefined,
          availableVersion: pkg?.version,
          ports: [s.port],
          webUrl: s.web_port ? `http://127.0.0.1:${s.web_port}` : undefined,
          sourceUrl: pkg?.url,
          hasChecksum: pkg ? pkg.sha256 !== null : undefined,
          exePath: s.exe_path ?? undefined,
          dataDir: s.data_dir ?? undefined,
          configPath: s.config_path,
          logPath: s.log_path,
        };
      });
    },
    subscribe: onServicesChanged,
    start: (id) => commands.startService(id),
    stop: (id) => commands.stopService(id),
    install: (id, onProgress) =>
      commands.installPackage(id, (e) => {
        if (e.event === "downloading") {
          onProgress({ stage: "downloading", received: e.received, total: e.total ?? undefined });
        } else {
          onProgress({ stage: e.event, received: 0 });
        }
      }),
    uninstall: (id) => commands.uninstallPackage(id),
    logs: (id) => commands.serviceLogs(id),
    reveal: (path) => revealPath(path),
  },

  sites: {
    async list(): Promise<SiteSummary[]> {
      const sites = await commands.listSites();
      return sites.map((s) => ({
        id: s.domain,
        name: s.domain.replace(/\.test$/, ""),
        domain: s.domain,
        rootPath: s.path,
        type: siteType(s.kind),
        // Real status is derived in the sites store from service state; the backend has none.
        status: "configured",
        httpsEnabled: true, // every .test site is served over Caddy's local HTTPS
        port: s.port ?? undefined,
        phpId: s.kind === "laravel" || s.kind === "static" || s.kind === "php" ? (s.php ?? undefined) : undefined,
        devCommand: s.dev_command ?? undefined,
      }));
    },
    scaffold: (kind, target, php, onProgress) =>
      commands.createProject(kind, target, php ?? null, (e) =>
        onProgress(e.event === "stage" ? { kind: "stage", label: e.label } : { kind: "line", text: e.text }),
      ),
    async add(site) {
      await commands.addSite(toRawSite(site));
    },
    async update(oldDomain, site) {
      await commands.updateSite(oldDomain, toRawSite(site));
    },
    async remove(domain) {
      await commands.removeSite(domain);
    },
    async setPhp(domain, php) {
      await commands.setSitePhp(domain, php ?? null);
    },
    async detect(path) {
      const d = await commands.detectProject(path);
      return { type: d.kind, reason: d.reason, hasDist: d.has_dist };
    },
    pickFolder,
    trustHttps: () => commands.trustHttps(),
    openTerminal: (domain) => commands.openTerminal(domain),
    async log(domain, source) {
      const r = await commands.siteLog(domain, source);
      return { text: r.text, path: r.path ?? undefined };
    },
  },

  databases: {
    list: () => commands.listDatabases(),
    create: (name) => commands.createDatabase(name),
    sizes: () => commands.databaseSizes(),
    async listBackups() {
      const items = await commands.listBackups();
      return items.map((b) => ({ file: b.file, database: b.database, sizeBytes: b.size, createdAt: b.created }));
    },
    backup: (database) => commands.createBackup(database),
    restore: (file, database, onProgress) =>
      commands.restoreBackup(file, database, (p) => onProgress({ sentBytes: p.sent, totalBytes: p.total })),
    importFile: (path, database, onProgress) =>
      commands.importSqlFile(path, database, (p) => onProgress({ sentBytes: p.sent, totalBytes: p.total })),
    removeBackup: (file) => commands.deleteBackup(file),
    pickSqlFile,
    listPostgres: () => commands.listPgDatabases(),
    postgresSizes: () => commands.pgDatabaseSizes(),
    createPostgres: (name) => commands.createPgDatabase(name),
  },

  query: {
    async run(engine, database, sql) {
      const r = await commands.runQuery(engine, database, sql);
      return { columns: r.columns, rows: r.rows, totalRows: r.total_rows, truncated: r.truncated, message: r.message ?? undefined, elapsedMs: r.elapsed_ms };
    },
    export: (engine, database, sql, format, dest) => commands.exportQuery(engine, database, sql, format, dest),
    schema: (engine, database) => commands.databaseSchema(engine, database),
    isReadOnly: (sql) => commands.sqlIsReadOnly(sql),
    pickExportFile,
  },

  ai: {
    chat: (model, messages) => commands.aiChat(model, messages),
    agentChat: (engine, database, model, messages) => commands.aiAgentChat(engine, database, model, messages),
    diagnoseChat: (model, messages) => commands.aiDiagnoseChat(model, messages),
    applyFileEdit: (path, find, replace) => commands.applyAiFileEdit(path, find, replace),
    async models() {
      const items = await commands.listAiModels();
      return items.map((m) => ({ name: m.name, sizeBytes: m.size, parameters: m.parameters, quantization: m.quantization }));
    },
    pull: (name, onProgress) =>
      commands.pullAiModel(name, (p) =>
        onProgress({ status: p.status, completedBytes: p.completed ?? undefined, totalBytes: p.total ?? undefined }),
      ),
    remove: (name) => commands.deleteAiModel(name),
  },

  terminal: {
    open: (domain, cols, rows, onEvent) => commands.terminalOpen(domain ?? null, cols, rows, onEvent),
    write: (id, data) => commands.terminalWrite(id, data),
    resize: (id, cols, rows) => commands.terminalResize(id, cols, rows),
    close: (id) => commands.terminalClose(id),
  },

  storage: {
    async list() {
      const items = await commands.getStorage();
      return items.map((i) => ({
        key: i.key as StorageLocation["key"], label: i.label, description: i.description, path: i.path,
        defaultPath: i.default_path, isDefault: i.is_default, exists: i.exists, sizeBytes: i.size_bytes,
      }));
    },
    async move(key, dest, onProgress) {
      const r = await commands.moveStorage(key, dest, (p) =>
        onProgress({ phase: p.phase === "finishing" ? "finishing" : "copying", copiedBytes: p.copied_bytes, totalBytes: p.total_bytes }),
      );
      return { oldRemoved: r.old_removed };
    },
    restart: () => commands.restartApp(),
  },

  system: {
    async paths() {
      const p = await commands.getPaths();
      return {
        root: p.root, packages: p.packages, data: p.data, config: p.conf,
        logs: p.logs, certificates: p.certs, sandbox: p.www,
      };
    },
    version: appVersion,
    setCloseToTray: (enabled) => commands.setCloseToTray(enabled),
  },
};
