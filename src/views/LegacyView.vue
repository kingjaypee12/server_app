<script setup lang="ts">
import { onMounted, onUnmounted, reactive, ref } from "vue";
import { Channel, invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { open as pickFolder } from "@tauri-apps/plugin-dialog";

interface Site {
  domain: string;
  kind: "laravel" | "static" | "spa" | "proxy";
  path: string;
  port: number | null;
}

interface ServiceInfo {
  id: string;
  name: string;
  installed: boolean;
  running: boolean;
  port: number;
}

interface AppPaths {
  root: string;
}
interface PackageStatus {
  id: string;
  name: string;
  version: string;
  installed: boolean;
}
// Mirrors the Rust `InstallEvent` enum (tagged by the `event` field).
type InstallEvent =
  | { event: "downloading"; received: number; total: number | null }
  | { event: "verifying" }
  | { event: "extracting" }
  | { event: "done" };

interface Progress {
  label: string;
  percent: number | null;
}

const paths = ref<AppPaths | null>(null);
const packages = ref<PackageStatus[]>([]);
const progress = reactive<Record<string, Progress | undefined>>({});
const errors = reactive<Record<string, string | undefined>>({});

const services = ref<ServiceInfo[]>([]);
const sites = ref<Site[]>([]);
const siteForm = reactive({ domain: "", kind: "laravel" as Site["kind"], path: "", port: 5173 });
const siteBusy = ref(false);
const siteError = ref<string | undefined>();
const siteNote = ref<string | undefined>();

const kindLabels: Record<Site["kind"], string> = {
  laravel: "Laravel",
  static: "Static files",
  spa: "Vue/SPA build",
  proxy: "Vue dev server",
};

async function loadSites() {
  sites.value = await invoke<Site[]>("list_sites");
}

async function browse() {
  const dir = await pickFolder({ directory: true, multiple: false });
  if (typeof dir === "string") siteForm.path = dir;
}

async function addSite() {
  siteError.value = undefined;
  siteNote.value = undefined;
  // Let people type just "blog"; the backend requires the full ".test" name.
  let domain = siteForm.domain.trim().toLowerCase();
  if (domain && !domain.endsWith(".test")) domain += ".test";
  const site: Site = {
    domain,
    kind: siteForm.kind,
    path: siteForm.kind === "proxy" ? "" : siteForm.path,
    port: siteForm.kind === "proxy" ? Number(siteForm.port) : null,
  };
  siteBusy.value = true;
  siteNote.value = "Approve the Windows prompt to update the hosts file…";
  try {
    sites.value = await invoke<Site[]>("add_site", { site });
    siteForm.domain = "";
    siteForm.path = "";
    siteNote.value = undefined;
  } catch (e) {
    siteError.value = String(e);
    siteNote.value = undefined;
  } finally {
    siteBusy.value = false;
  }
}

async function removeSite(domain: string) {
  siteError.value = undefined;
  siteBusy.value = true;
  try {
    sites.value = await invoke<Site[]>("remove_site", { domain });
  } catch (e) {
    siteError.value = String(e);
  } finally {
    siteBusy.value = false;
  }
}

async function trustHttps() {
  siteError.value = undefined;
  siteNote.value = undefined;
  try {
    await invoke("trust_https");
    siteNote.value = "HTTPS certificate trusted. Restart your browser if it still warns.";
  } catch (e) {
    siteError.value = String(e);
  }
}

const databases = ref<string[]>([]);
const newDbName = ref("");
const dbError = ref<string | undefined>();

const dbRunning = () => services.value.some((s) => s.id === "mariadb" && s.running);

async function loadDatabases() {
  if (!dbRunning()) {
    databases.value = [];
    return;
  }
  try {
    databases.value = await invoke<string[]>("list_databases");
    dbError.value = undefined;
  } catch (e) {
    dbError.value = String(e);
  }
}

async function createDatabase() {
  const name = newDbName.value.trim();
  if (!name) return;
  try {
    await invoke("create_database", { name });
    newDbName.value = "";
    dbError.value = undefined;
  } catch (e) {
    dbError.value = String(e);
  }
  await loadDatabases();
}
const busy = reactive<Record<string, boolean>>({});
const logsFor = ref<string | null>(null);
const logText = ref("");

async function refresh() {
  packages.value = await invoke<PackageStatus[]>("list_packages");
  services.value = await invoke<ServiceInfo[]>("list_services");
  await loadDatabases();
}

async function toggleService(s: ServiceInfo) {
  errors[s.id] = undefined;
  busy[s.id] = true;
  try {
    await invoke(s.running ? "stop_service" : "start_service", { id: s.id });
  } catch (e) {
    errors[s.id] = String(e);
  } finally {
    busy[s.id] = false;
    await refresh();
    await loadLogs();
  }
}

async function loadLogs() {
  if (logsFor.value) {
    logText.value = await invoke<string>("service_logs", { id: logsFor.value });
  }
}

function toggleLogs(id: string) {
  logsFor.value = logsFor.value === id ? null : id;
  logText.value = "";
  loadLogs();
}

// Poll while the window is open so status and logs stay current (also catches crashes).
let timer: number | undefined;

async function install(id: string) {
  errors[id] = undefined;
  progress[id] = { label: "Starting…", percent: 0 };

  // A Channel lets Rust push messages to us while the command is still running.
  const onEvent = new Channel<InstallEvent>();
  onEvent.onmessage = (msg) => {
    if (msg.event === "downloading") {
      const pct = msg.total ? Math.round((msg.received / msg.total) * 100) : null;
      progress[id] = { label: `Downloading ${pct ?? ""}${pct !== null ? "%" : ""}`, percent: pct };
    } else if (msg.event === "verifying") {
      progress[id] = { label: "Verifying…", percent: 100 };
    } else if (msg.event === "extracting") {
      progress[id] = { label: "Extracting…", percent: 100 };
    }
  };

  try {
    await invoke("install_package", { id, onEvent });
  } catch (e) {
    errors[id] = String(e);
  } finally {
    progress[id] = undefined;
    await refresh();
  }
}

async function uninstall(id: string) {
  errors[id] = undefined;
  try {
    await invoke("uninstall_package", { id });
  } catch (e) {
    errors[id] = String(e);
  }
  await refresh();
}

onMounted(async () => {
  paths.value = await invoke<AppPaths>("get_paths");
  await refresh();
  await loadSites();
  timer = window.setInterval(async () => {
    services.value = await invoke<ServiceInfo[]>("list_services");
    await loadLogs();
  }, 1500);
});

onUnmounted(() => window.clearInterval(timer));
</script>

<template>
  <main class="wrap">
    <h1>ServerApp</h1>
    <p class="sub">Local dev environment</p>

    <section>
      <h2>Services</h2>
      <ul class="list">
        <li v-for="s in services" :key="s.id">
          <div class="row">
            <div class="name">
              <span class="dot" :class="{ on: s.running }"></span>
              <strong>{{ s.name }}</strong>
              <span class="muted">port {{ s.port }}</span>
            </div>
            <div class="actions">
              <button v-if="s.id === 'caddy' && s.running" class="ghost" @click="openUrl('http://localhost:' + s.port)">Open</button>
              <button class="ghost" @click="toggleLogs(s.id)">Logs</button>
              <button :disabled="busy[s.id] || !s.installed" @click="toggleService(s)">
                {{ !s.installed ? "Not installed" : busy[s.id] ? "…" : s.running ? "Stop" : "Start" }}
              </button>
            </div>
          </div>
          <p v-if="errors[s.id]" class="err">{{ errors[s.id] }}</p>
          <pre v-if="logsFor === s.id" class="log">{{ logText || "(no log output yet)" }}</pre>
        </li>
      </ul>
    </section>

    <section>
      <h2>Sites</h2>
      <form class="siteform" @submit.prevent="addSite">
        <input v-model="siteForm.domain" placeholder="blog  (becomes blog.test)" />
        <select v-model="siteForm.kind">
          <option v-for="(label, k) in kindLabels" :key="k" :value="k">{{ label }}</option>
        </select>
        <template v-if="siteForm.kind === 'proxy'">
          <input v-model.number="siteForm.port" type="number" class="port" placeholder="5173" />
        </template>
        <template v-else>
          <input v-model="siteForm.path" placeholder="Project folder" />
          <button type="button" class="ghost" @click="browse">Browse…</button>
        </template>
        <button type="submit" :disabled="siteBusy">Add site</button>
      </form>
      <p v-if="siteNote" class="muted0">{{ siteNote }}</p>
      <p v-if="siteError" class="err">{{ siteError }}</p>
      <ul class="list dbs">
        <li v-for="s in sites" :key="s.domain">
          <div class="row">
            <div class="name">
              <strong>{{ s.domain }}</strong>
              <span class="muted">{{ kindLabels[s.kind] }}</span>
            </div>
            <div class="actions">
              <button class="ghost" @click="openUrl('https://' + s.domain)">Open</button>
              <button class="ghost" :disabled="siteBusy" @click="removeSite(s.domain)">Remove</button>
            </div>
          </div>
          <div class="muted0 path">{{ s.kind === "proxy" ? "→ 127.0.0.1:" + s.port : s.path }}</div>
        </li>
        <li v-if="!sites.length" class="muted0">No sites yet.</li>
      </ul>
      <p class="muted0">
        First time? Start Caddy once with a site added, then
        <button class="ghost small" @click="trustHttps">Trust HTTPS certificate</button>
      </p>
    </section>

    <section>
      <h2>Databases</h2>
      <p v-if="!dbRunning()" class="muted0">Start MariaDB to manage databases.</p>
      <template v-else>
        <form class="row" @submit.prevent="createDatabase">
          <input v-model="newDbName" placeholder="new_database_name" />
          <button type="submit">Create</button>
        </form>
        <p v-if="dbError" class="err">{{ dbError }}</p>
        <ul class="list dbs">
          <li v-for="d in databases" :key="d">{{ d }}</li>
          <li v-if="!databases.length" class="muted0">No databases yet.</li>
        </ul>
        <p class="muted0">
          Laravel <code>.env</code>: <code>DB_HOST=127.0.0.1</code> <code>DB_USERNAME=root</code>
          <code>DB_PASSWORD=</code> (empty)
        </p>
      </template>
    </section>

    <section>
      <h2>Packages</h2>
      <ul class="list">
        <li v-for="p in packages" :key="p.id">
          <div class="row">
            <div class="name">
              <strong>{{ p.name }}</strong>
              <span class="muted">{{ p.version }}</span>
            </div>
            <span v-if="progress[p.id]" class="muted">{{ progress[p.id]!.label }}</span>
            <button v-else-if="!p.installed" @click="install(p.id)">Install</button>
            <template v-else>
              <span class="ok">Installed</span>
              <button class="ghost" @click="uninstall(p.id)">Remove</button>
            </template>
          </div>
          <div v-if="progress[p.id]" class="bar">
            <div class="fill" :style="{ width: (progress[p.id]!.percent ?? 5) + '%' }"></div>
          </div>
          <p v-if="errors[p.id]" class="err">{{ errors[p.id] }}</p>
        </li>
      </ul>
    </section>

    <section v-if="paths">
      <h2>Data folder</h2>
      <code>{{ paths.root }}</code>
    </section>
  </main>
</template>

<style scoped>
/* Temporary "Classic view": the original working UI, kept until the redesigned pages replace it.
   Scoped so none of these plain-element styles can leak into the new theme. */
.wrap {
  font-family: Inter, "Segoe UI", sans-serif;
  color: #0f0f0f;
  background: #f6f6f6;
  max-width: 720px;
  margin: 0 auto;
  padding: 32px 24px;
  min-height: 100%;
}
h1 { margin: 0; }
.sub { margin: 0 0 24px; color: #777; }
.muted { color: #777; margin-left: 8px; }
.ok { color: #1f9d55; margin-right: 8px; }
.err { color: #c0392b; margin: 6px 0 0; font-size: 0.9em; white-space: pre-wrap; }
.actions { display: flex; gap: 6px; }
.name { display: flex; align-items: center; }
.dot { width: 10px; height: 10px; border-radius: 50%; background: #bbb; margin-right: 8px; }
.dot.on { background: #2ecc71; }
button:disabled { opacity: 0.5; cursor: default; }
.muted0 { color: #777; font-size: 0.9em; }
input { flex: 1; margin-right: 8px; padding: 6px 10px; border: 1px solid #bbb; border-radius: 6px; }
.dbs { margin-top: 10px; }
.siteform { display: flex; flex-wrap: wrap; gap: 8px; }
.siteform input { margin-right: 0; min-width: 140px; }
.siteform .port { flex: 0 0 90px; min-width: 0; }
select { padding: 6px 10px; border-radius: 6px; border: 1px solid #bbb; }
.path { margin-top: 4px; word-break: break-all; }
button.small { padding: 2px 8px; font-size: 0.85em; }
.log { background: #111; color: #ddd; padding: 8px 10px; border-radius: 6px; margin: 8px 0 0; max-height: 200px; overflow: auto; font-size: 12px; white-space: pre-wrap; }
.list { list-style: none; padding: 0; display: grid; gap: 8px; }
.list li { padding: 10px 14px; background: #fff; border-radius: 8px; box-shadow: 0 1px 2px rgba(0,0,0,.12); }
.row { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
.bar { height: 6px; background: #e3e3e3; border-radius: 3px; margin-top: 8px; overflow: hidden; }
.fill { height: 100%; background: #396cd8; transition: width .2s; }
button { border: 1px solid #396cd8; background: #396cd8; color: #fff; border-radius: 6px; padding: 5px 14px; cursor: pointer; }
button.ghost { background: transparent; color: #396cd8; }
code { background: #e8e8e8; padding: 4px 8px; border-radius: 6px; }
@media (prefers-color-scheme: dark) {
  .wrap { color: #f6f6f6; background: #2f2f2f; }
  .list li { background: #3a3a3a; }
  .bar { background: #555; }
  code { background: #444; }
}
</style>
