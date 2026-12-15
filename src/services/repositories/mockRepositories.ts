import type { ServiceSummary, ServiceStatus } from "../../types/service";
import type { SiteSummary } from "../../types/site";
import type { DatabaseBackup, Repositories } from "./types";

/**
 * Realistic MOCK data for visual development in a plain browser (`npm run dev`).
 * Never used inside the Tauri app. The UI shows a visible "Mock data" badge when active.
 */
const wait = (ms = 250) => new Promise((r) => setTimeout(r, ms));
const ROOT = "C:/Users/dev/AppData/Local/ServerApp";

function svc(
  id: string, name: string, description: string, status: ServiceStatus, version: string,
  port: number, exe: string, config: string, hasData = true,
): ServiceSummary {
  const installed = status !== "not_installed";
  return {
    id, name, description, status,
    installedVersions: installed ? [version] : [],
    activeVersion: installed ? version : undefined,
    availableVersion: version,
    ports: [port],
    sourceUrl: `https://example.invalid/${id}/${version}.zip`,
    hasChecksum: id !== "redis",
    exePath: installed ? `${ROOT}/packages/${id}/${version}/${exe}` : undefined,
    dataDir: hasData ? `${ROOT}/data/${id}` : undefined,
    configPath: `${ROOT}/conf/${config}`,
    logPath: `${ROOT}/logs/${id}.log`,
  };
}

let services: ServiceSummary[] = [
  svc("caddy", "Caddy", "Web server and reverse proxy", "running", "2.11.9", 80, "caddy.exe", "Caddyfile"),
  svc("php", "PHP 8.4 (FastCGI)", "PHP FastCGI runtime", "running", "8.4.28", 9000, "php-cgi.exe", "php.ini", false),
  svc("php83", "PHP 8.3 (FastCGI)", "PHP FastCGI runtime", "stopped", "8.3.37", 9083, "php-cgi.exe", "php83.ini", false),
  svc("php85", "PHP 8.5 (FastCGI)", "PHP FastCGI runtime", "not_installed", "8.5.13", 9085, "php-cgi.exe", "php85.ini", false),
  svc("mariadb", "MariaDB", "Relational database", "running", "11.8.9", 3306, "bin/mariadbd.exe", "my.ini"),
  svc("redis", "Redis", "In-memory cache", "not_installed", "5.0.14.1", 6379, "redis-server.exe", "redis.conf"),
  svc("nginx", "Nginx", "Alternative web server", "not_installed", "1.30.8", 80, "nginx.exe", "nginx.conf", false),
  svc("apache", "Apache", "Alternative web server", "not_installed", "2.4.71", 80, "Apache24/bin/httpd.exe", "httpd.conf", false),
  svc("postgresql", "PostgreSQL", "Relational database", "not_installed", "18.7", 5432, "bin/postgres.exe", "postgresql.conf"),
  svc("ollama", "Ollama", "Local AI models", "stopped", "0.40.21", 11434, "ollama.exe", ""),
  { ...svc("mailpit", "Mailpit", "Catches outgoing mail", "stopped", "1.34.1", 1025, "mailpit.exe", ""), webUrl: "http://127.0.0.1:8025" },
];

let sites: SiteSummary[] = [
  { id: "blog.test", name: "Blog", domain: "blog.test", rootPath: "C:/projects/blog", type: "laravel", status: "configured", phpVersion: "8.4", httpsEnabled: true },
  { id: "crm.test", name: "CRM", domain: "crm.test", rootPath: "C:/projects/crm", type: "laravel", status: "configured", phpVersion: "8.3", httpsEnabled: true },
  { id: "app.test", name: "Frontend", domain: "app.test", rootPath: "", type: "proxy", status: "configured", httpsEnabled: true, port: 5173 },
];

const READ_SQL = /^\s*(select|show|desc|explain)/i;
const databases = ["blog", "crm"];
const pgDatabases: string[] = [];
let aiModels = [
  { name: "llama3.2:3b", sizeBytes: 2_019_393_189, parameters: "3.2B", quantization: "Q4_K_M" },
];
/** Pretend to feed a 10 MB file to the database so the progress bar can be seen in a browser. */
async function fakeProgress(onProgress: (p: { sentBytes: number; totalBytes: number }) => void) {
  const totalBytes = 10_000_000;
  for (let sentBytes = 0; sentBytes <= totalBytes; sentBytes += 1_000_000) {
    onProgress({ sentBytes, totalBytes });
    await wait(300);
  }
}
let backups: DatabaseBackup[] = [
  { file: "blog_20251201-090000.sql", database: "blog", sizeBytes: 1_204_551, createdAt: 1_764_579_600 },
];

const set = (id: string, patch: Partial<ServiceSummary>) => {
  services = services.map((s) => (s.id === id ? { ...s, ...patch } : s));
};

export const mockRepositories: Repositories = {
  source: "mock",
  services: {
    async list() {
      await wait();
      return services.map((s) => ({ ...s }));
    },
    // The mock has no backend to push changes; the store's slow fallback refresh covers it.
    subscribe: async () => () => {},
    async start(id) {
      await wait(700);
      set(id, { status: "running" });
    },
    async stop(id) {
      await wait(500);
      set(id, { status: "stopped" });
    },
    async install(id, onProgress) {
      const total = 40 * 1024 * 1024;
      for (let received = 0; received < total; received += total / 20) {
        onProgress({ stage: "downloading", received, total });
        await wait(120);
      }
      onProgress({ stage: "verifying", received: 0 });
      await wait(500);
      onProgress({ stage: "extracting", received: 0 });
      await wait(900);
      const s = services.find((x) => x.id === id);
      if (s) {
        set(id, {
          status: "stopped",
          installedVersions: [s.availableVersion ?? ""],
          activeVersion: s.availableVersion,
          exePath: `${ROOT}/packages/${id}/${s.availableVersion}/${id}.exe`,
        });
      }
      onProgress({ stage: "done", received: 0 });
    },
    async uninstall(id) {
      await wait(500);
      set(id, { status: "not_installed", installedVersions: [], activeVersion: undefined, exePath: undefined });
    },
    async logs(id) {
      await wait(150);
      const now = new Date().toISOString();
      return `[${now}] ${id} started\n[${now}] listening on port\n[${now}] ready to accept connections\n`;
    },
    async reveal() {
      await wait(50);
    },
  },
  sites: {
    async list() {
      await wait();
      return sites.map((s) => ({ ...s }));
    },
    async scaffold(kind, target, _php, onProgress) {
      if (kind === "wordpress") {
        onProgress({ kind: "stage", label: "Downloading WordPress" });
        await wait(600);
        onProgress({ kind: "stage", label: "Creating the database and wp-config.php" });
        await wait(400);
        const db = "wp_" + target.split(/[\\/]/).pop()!.toLowerCase().replace(/[^a-z0-9]/g, "_");
        onProgress({ kind: "line", text: `Database "${db}" created (user root, no password).` });
        onProgress({ kind: "line", text: "Open the site in your browser to finish the WordPress install (site title and admin account)." });
        return;
      }
      onProgress({ kind: "stage", label: kind === "laravel" ? "Downloading Composer" : "Creating the Vue project" });
      await wait(600);
      onProgress({ kind: "stage", label: kind === "laravel" ? "Creating the Laravel project with Composer" : "Installing npm packages" });
      for (const text of ["Creating a \"laravel/laravel\" project at \"" + target + "\"", "Installing laravel/laravel (v12.0.0)", "  - Installing laravel/framework (v12.1.0)", "Generating optimized autoload files", "Application key set successfully."]) {
        onProgress({ kind: "line", text });
        await wait(350);
      }
    },
    async add(site) {
      await wait(900);
      if (sites.some((s) => s.id === site.domain)) throw `${site.domain} already exists`;
      sites.push({
        id: site.domain, name: site.domain.replace(/\.test$/, ""), domain: site.domain,
        rootPath: site.rootPath, type: site.type, status: "configured", httpsEnabled: true, port: site.port, phpId: site.php,
      });
    },
    async update(oldDomain, site) {
      await wait(500);
      if (site.domain !== oldDomain && sites.some((s) => s.id === site.domain)) throw `${site.domain} already exists`;
      sites = sites.map((s) =>
        s.id === oldDomain
          ? { ...s, id: site.domain, domain: site.domain, name: site.domain.replace(/\.test$/, ""), rootPath: site.rootPath, type: site.type, port: site.port, phpId: site.php, devCommand: site.devCommand }
          : s,
      );
    },
    async remove(domain) {
      await wait(400);
      sites = sites.filter((s) => s.id !== domain);
    },
    async setPhp(domain, php) {
      await wait(400);
      sites = sites.map((s) => (s.id === domain ? { ...s, phpId: php } : s));
    },
    async detect(path) {
      await wait(300);
      if (/missing/i.test(path)) throw `folder does not exist: ${path}`;
      if (/shop|blog|crm|laravel/i.test(path))
        return { type: "laravel", reason: "Found artisan and composer.json: a Laravel project", hasDist: false };
      return { type: "static", reason: "Found index.html: a static site", hasDist: false };
    },
    async pickFolder() {
      await wait(200);
      return "C:/projects/shop";
    },
    async trustHttps() {
      await wait(600);
    },
    async openTerminal() {
      await wait(100);
    },
    async log(domain, source) {
      await wait(150);
      const now = new Date().toISOString();
      return {
        path: `${ROOT}/logs/sites/${domain}.log`,
        text:
          source === "wordpress"
            ? `[${now}] PHP Warning:  Undefined array key "title" in wp-content/themes/twentytwentyfive/functions.php on line 12\n`
            : source === "laravel"
            ? `[${now}] local.ERROR: Undefined variable $user {"exception":"[object] (ErrorException)"}\n[${now}] local.INFO: Order 1042 created\n`
            : `${now}\tinfo\thttp.log.access.log0\thandled request\t{"method":"GET","uri":"/","status":200}\n${now}\tinfo\thttp.log.access.log0\thandled request\t{"method":"GET","uri":"/api/user","status":404}\n`,
      };
    },
  },

  databases: {
    async list() {
      await wait();
      const db = services.find((x) => x.id === "mariadb");
      if (db?.status !== "running") throw "MariaDB is not running. Start it first";
      return [...databases];
    },
    async sizes() {
      await wait();
      return Object.fromEntries(databases.map((d, i) => [d, (i + 1) * 3_400_000]));
    },
    async create(name) {
      await wait(500);
      if (databases.includes(name)) throw `Can't create database '${name}'; database exists`;
      databases.push(name);
    },
    async listBackups() {
      await wait();
      return [...backups];
    },
    async backup(database) {
      await wait(800);
      const file = `${database}_20260102-030025.sql`;
      backups = [{ file, database, sizeBytes: 48_213, createdAt: Math.floor(Date.now() / 1000) }, ...backups];
      return file;
    },
    async restore(_file, _database, onProgress) {
      await fakeProgress(onProgress);
    },
    async importFile(_path, database, onProgress) {
      await fakeProgress(onProgress);
      if (!databases.includes(database)) databases.push(database);
    },
    async removeBackup(file) {
      await wait(300);
      backups = backups.filter((b) => b.file !== file);
    },
    // No native file dialog in a plain browser.
    pickSqlFile: async () => "C:/Users/dev/Downloads/shop_export.sql",
    async listPostgres() {
      await wait();
      return [...pgDatabases];
    },
    async postgresSizes() {
      await wait();
      return Object.fromEntries(pgDatabases.map((d) => [d, 8_000_000]));
    },
    async createPostgres(name) {
      await wait(500);
      if (pgDatabases.includes(name)) throw `database "${name}" already exists`;
      pgDatabases.push(name);
    },
  },

  query: {
    async run(_engine, _database, sql) {
      await wait(400);
      if (/\bfail\b/i.test(sql)) throw "ERROR 1064 (42000): You have an error in your SQL syntax";
      if (!READ_SQL.test(sql)) return { columns: [], rows: [], totalRows: 0, truncated: false, message: "2 rows affected", elapsedMs: 12 };
      const rows = Array.from({ length: 1000 }, (_, i): (string | null)[] => [String(i + 1), `User ${i + 1}`, i % 7 === 0 ? null : `user${i + 1}@example.test`]);
      return { columns: ["id", "name", "email"], rows, totalRows: 2500, truncated: true, elapsedMs: 38 };
    },
    async export() {
      await wait(300);
      return 2500;
    },
    async schema() {
      await wait(200);
      return [
        { name: "users", columns: [{ name: "id", type: "bigint unsigned" }, { name: "name", type: "varchar(255)" }, { name: "email", type: "varchar(255)" }] },
        { name: "orders", columns: [{ name: "id", type: "bigint unsigned" }, { name: "user_id", type: "bigint unsigned" }, { name: "total", type: "decimal(10,2)" }] },
      ];
    },
    isReadOnly: async (sql) => READ_SQL.test(sql),
    pickExportFile: async (format, name) => `C:/Users/dev/${name}.${format}`,
  },

  ai: {
    async agentChat(_engine, _database, _model, messages) {
      await wait(1200);
      const asked = messages[messages.length - 1]?.content ?? "";
      // Like the real assistant: a request for a query gets SQL back, a question gets an answer.
      if (/quer|sql|write|show me/i.test(asked)) {
        const fence = "`".repeat(3);
        return { content: ["Here you go:", "", fence + "sql", "SELECT * FROM instruments LIMIT 10;", fence].join("\n"), steps: [] };
      }
      return {
        content: "There are 42 school instruments.",
        steps: [{ tool: "run_select", input: "SELECT COUNT(*) FROM instruments", summary: "1 row", error: false }],
      };
    },
    async diagnoseChat() {
      await wait(1200);
      return {
        content: "PHP 8.3 is not running, so blog.test answers with a 502. I proposed starting it, and a fix for the database port in .env.",
        steps: [
          { tool: "check_site", input: "blog.test", summary: "2 problems", error: false },
          { tool: "service_logs", input: "php83", summary: "40 lines read, 0 look like errors or warnings.", error: false },
        ],
        actions: [
          { kind: "start_service", id: "php83", name: "PHP 8.3 (FastCGI)", reason: "blog.test uses PHP 8.3, which is stopped." },
          { kind: "edit_file", path: "C:\\Sites\\blog\\.env", find: "DB_PORT=3307", replace: "DB_PORT=3306", reason: "MariaDB listens on 3306, not 3307." },
        ],
      };
    },
    async applyFileEdit() {
      await wait(400);
      return "C:\\Sites\\blog\\.env.serverapp-bak-1";
    },
    async chat() {
      await wait(800);
      const fence = "`".repeat(3);
      return [
        "Here is a query that should do it:",
        "",
        `${fence}sql`,
        "SELECT u.name, COUNT(o.id) AS orders",
        "FROM users u",
        "JOIN orders o ON o.user_id = u.id",
        "GROUP BY u.id",
        "ORDER BY orders DESC",
        "LIMIT 5;",
        fence,
      ].join("\n");
    },
    async models() {
      await wait();
      return [...aiModels];
    },
    async pull(name, onProgress) {
      const totalBytes = 2_000_000_000;
      onProgress({ status: "pulling manifest" });
      for (let completedBytes = 0; completedBytes <= totalBytes; completedBytes += 250_000_000) {
        onProgress({ status: "downloading", completedBytes, totalBytes });
        await wait(300);
      }
      onProgress({ status: "success" });
      aiModels = [...aiModels.filter((m) => m.name !== name), { name, sizeBytes: totalBytes, parameters: "3.2B", quantization: "Q4_K_M" }];
    },
    async remove(name) {
      await wait(300);
      aiModels = aiModels.filter((m) => m.name !== name);
    },
  },

  // A tiny fake shell for browser development: echoes what you type and "runs" nothing.
  terminal: (() => {
    const handlers = new Map<number, (e: { kind: "data"; text: string } | { kind: "exit" }) => void>();
    let nextId = 0;
    return {
      async open(domain, _cols, _rows, onEvent) {
        const id = ++nextId;
        handlers.set(id, onEvent);
        setTimeout(() => onEvent({ kind: "data", text: `Mock terminal${domain ? ` for ${domain}` : ""}\r\nPS C:\\> ` }), 50);
        return id;
      },
      async write(id, data) {
        const h = handlers.get(id);
        if (!h) return;
        h({ kind: "data", text: data === "\r" ? "\r\nPS C:\\> " : data });
      },
      async resize() {},
      async close(id) {
        handlers.delete(id);
      },
    };
  })(),

  storage: (() => {
    const defaults = { ollama: `${ROOT}/data/ollama/models`, mariadb: `${ROOT}/data/mariadb`, postgresql: `${ROOT}/data/postgresql`, packages: `${ROOT}/packages` };
    const sizes = { ollama: 4_700_000_000, mariadb: 220_000_000, postgresql: 60_000_000, packages: 2_100_000_000 };
    const meta = {
      ollama: ["Ollama models", "Downloaded AI models. Often many GB."],
      mariadb: ["MariaDB databases", "The folder holding all MariaDB databases."],
      postgresql: ["PostgreSQL databases", "The folder holding all PostgreSQL databases."],
      packages: ["Program files", "Downloaded PHP, Caddy, MariaDB, Ollama and the other programs."],
    } as const;
    const current: Record<string, string> = { ...defaults };
    return {
      async list() {
        await wait();
        return (Object.keys(defaults) as (keyof typeof defaults)[]).map((key) => ({
          key, label: meta[key][0], description: meta[key][1], path: current[key], defaultPath: defaults[key],
          isDefault: current[key] === defaults[key], exists: true, sizeBytes: sizes[key],
        }));
      },
      async move(key, dest, onProgress) {
        for (let i = 1; i <= 5; i++) {
          onProgress({ phase: "copying", copiedBytes: (sizes[key] * i) / 5, totalBytes: sizes[key] });
          await wait(300);
        }
        onProgress({ phase: "finishing", copiedBytes: sizes[key], totalBytes: sizes[key] });
        current[key] = dest;
        return { oldRemoved: true };
      },
      async restart() {},
    };
  })(),

  system: {
    async paths() {
      return {
        root: ROOT, packages: `${ROOT}/packages`, data: `${ROOT}/data`, config: `${ROOT}/conf`,
        logs: `${ROOT}/logs`, certificates: `${ROOT}/certs`, sandbox: `${ROOT}/www`,
      };
    },
    version: async () => "0.1.0",
    setCloseToTray: async () => {},
  },
};
