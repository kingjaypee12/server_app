import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { useNotifications } from "../composables/useNotifications";
import { repositories } from "../services/repositories";
import { toMessage } from "../services/tauri/commands";
import type { InstallProgress, ServiceSummary } from "../types/service";
import { DEFAULT_PHP, isPhpId } from "../utils/php";
import { useActivityStore } from "./activity";
import { useSettingsStore, type WebServerId } from "./settings";

export interface InstallJob {
  id: string;
  name: string;
  progress: InstallProgress;
  finished: boolean;
  error?: string;
}

/**
 * Order used by Start All (Stop All uses the reverse): data services first, web server last.
 * TODO: move this ordering into the Rust backend once it exposes start-all with dependencies.
 */
const START_ORDER = ["mariadb", "postgresql", "redis", "mailpit", "ollama", "php", "php83", "php85", "caddy", "nginx", "apache"];
const WEB_SERVER_IDS = ["caddy", "nginx", "apache"];

export const useServicesStore = defineStore("services", () => {
  const raw = ref<ServiceSummary[]>([]);
  const loading = ref(true); // true only until the first load finishes
  const loadError = ref<string | undefined>();
  /** In-flight single-service operations. */
  const ops = ref<Record<string, "starting" | "stopping">>({});
  /** Last backend error per service, kept until it starts successfully. */
  const failures = ref<Record<string, string>>({});
  const bulk = ref<"start" | "stop" | undefined>();

  const activity = useActivityStore();
  const settings = useSettingsStore();
  const { notify } = useNotifications();

  /** What the UI shows: backend state overlaid with in-flight operations and recent failures. */
  const services = computed<ServiceSummary[]>(() =>
    raw.value.map((s) => {
      const op = ops.value[s.id];
      if (op) return { ...s, status: op };
      if (installJob.value?.id === s.id && !installJob.value.finished) return { ...s, status: "installing" };
      const failure = failures.value[s.id];
      if (failure && s.status === "stopped") return { ...s, status: "error", message: failure };
      return s;
    }),
  );

  const installed = computed(() => services.value.filter((s) => s.status !== "not_installed"));
  const runningCount = computed(() => services.value.filter((s) => s.status === "running").length);
  /** Every PHP version the app knows, installed or not. */
  const phpServices = computed(() => services.value.filter((s) => isPhpId(s.id)));
  const installedPhp = computed(() => phpServices.value.filter((s) => s.status !== "not_installed" && s.status !== "installing"));
  /**
   * Overview list: everything except PHP versions that are not installed, so three PHP rows do not
   * crowd the list. The default PHP row stays when no version is installed, so Install is offered.
   */
  const overviewServices = computed(() =>
    services.value.filter(
      (s) => !isPhpId(s.id) || !["not_installed"].includes(s.status) || (s.id === DEFAULT_PHP && installedPhp.value.length === 0),
    ),
  );
  const busy = computed(() => Object.keys(ops.value).length > 0 || bulk.value !== undefined);
  /** The web server that serves the sites: the one running now, otherwise the one chosen in Settings. */
  const webServer = computed(
    () => services.value.find((s) => WEB_SERVER_IDS.includes(s.id) && s.status === "running") ?? byId(settings.webServer),
  );

  function byId(id: string) {
    return services.value.find((s) => s.id === id);
  }

  function setOp(id: string, op: "starting" | "stopping" | undefined) {
    const next = { ...ops.value };
    if (op) next[id] = op;
    else delete next[id];
    ops.value = next;
  }

  function setFailure(id: string, message: string | undefined) {
    const next = { ...failures.value };
    if (message) next[id] = message;
    else delete next[id];
    failures.value = next;
  }

  async function load() {
    try {
      raw.value = await repositories.services.list();
      loadError.value = undefined;
      // A service that is genuinely running no longer has a failure to show.
      for (const s of raw.value) if (s.status === "running") setFailure(s.id, undefined);
    } catch (e) {
      loadError.value = toMessage(e);
    } finally {
      loading.value = false;
    }
  }

  async function start(id: string, opts: { quiet?: boolean } = {}): Promise<boolean> {
    const name = byId(id)?.name ?? id;
    setOp(id, "starting");
    try {
      await repositories.services.start(id); // only claim success after this resolves
      setFailure(id, undefined);
      activity.record("success", `${name} started`);
      if (!opts.quiet) notify("success", `${name} started`);
      return true;
    } catch (e) {
      setFailure(id, toMessage(e));
      activity.record("error", `${name} failed to start`);
      if (!opts.quiet) notify("error", `${name} failed to start`);
      return false;
    } finally {
      await load();
      setOp(id, undefined);
    }
  }

  async function stop(id: string, opts: { quiet?: boolean } = {}): Promise<boolean> {
    const name = byId(id)?.name ?? id;
    setOp(id, "stopping");
    try {
      await repositories.services.stop(id);
      setFailure(id, undefined);
      activity.record("info", `${name} stopped`);
      if (!opts.quiet) notify("success", `${name} stopped`);
      return true;
    } catch (e) {
      activity.record("error", `${name} failed to stop`);
      if (!opts.quiet) notify("error", `${name} failed to stop: ${toMessage(e)}`);
      return false;
    } finally {
      await load();
      setOp(id, undefined);
    }
  }

  /** Run `action` over the installed services in order, then report an honest summary. */
  async function runAll(kind: "start" | "stop", only?: string[]) {
    if (bulk.value) return;
    bulk.value = kind;
    const order = kind === "start" ? START_ORDER : [...START_ORDER].reverse();
    const wanted = kind === "start" ? "stopped" : "running";
    let ok = 0;
    const failed: string[] = [];
    try {
      for (const id of order) {
        // Check the backend-reported state, not the overlay (which shows "error" after a failure).
        const current = raw.value.find((s) => s.id === id);
        if (!current || current.status !== wanted) continue;
        if (only && !only.includes(id)) continue;
        // Only one web server can hold ports 80 and 443: Start All uses the chosen one.
        if (kind === "start" && !only && WEB_SERVER_IDS.includes(id) && id !== settings.webServer) continue;
        const done = kind === "start" ? await start(id, { quiet: true }) : await stop(id, { quiet: true });
        if (done) ok += 1;
        else failed.push(current.name);
      }
    } finally {
      bulk.value = undefined;
    }
    const verb = kind === "start" ? "Started" : "Stopped";
    if (failed.length) {
      const text = `${verb} ${ok}, failed: ${failed.join(", ")}`;
      activity.record("warning", text);
      notify("error", text);
    } else if (ok > 0) {
      activity.record("success", `${verb} ${ok} service${ok === 1 ? "" : "s"}`);
      notify("success", `${verb} ${ok} service${ok === 1 ? "" : "s"}`);
    } else {
      // A launch-time start that finds everything already running has nothing worth telling the user.
      if (!only) notify("info", kind === "start" ? "Nothing to start" : "Nothing is running");
    }
  }

  /**
   * Make `id` the web server for your sites. Only one can hold ports 80/443, so a running one is stopped first.
   * If a web server was running and the new one is installed, the new one is started in its place.
   */
  async function switchWebServer(id: WebServerId): Promise<boolean> {
    if (bulk.value || ops.value[id]) return false;
    const name = byId(id)?.name ?? id;
    const wasRunning = raw.value.some((s) => WEB_SERVER_IDS.includes(s.id) && s.status === "running");
    for (const s of raw.value) {
      if (WEB_SERVER_IDS.includes(s.id) && s.id !== id && s.status === "running") {
        if (!(await stop(s.id, { quiet: true }))) {
          notify("error", `Could not stop ${s.name}, so ${name} was not started`);
          return false;
        }
      }
    }
    settings.webServer = id;
    const target = raw.value.find((s) => s.id === id);
    if (wasRunning && target && target.status === "stopped") return start(id);
    if (!wasRunning) notify("success", `${name} is now your web server`);
    return true;
  }

  async function restart(id: string): Promise<boolean> {
    const name = byId(id)?.name ?? id;
    if (!(await stop(id, { quiet: true }))) {
      notify("error", `${name} could not be restarted`);
      return false;
    }
    const ok = await start(id, { quiet: true });
    if (ok) notify("success", `${name} restarted`);
    else notify("error", `${name} stopped but failed to start again`);
    return ok;
  }

  /** The install currently shown in the progress dialog (one at a time). */
  const installJob = ref<InstallJob | undefined>();

  async function install(id: string) {
    if (installJob.value && !installJob.value.finished) return;
    const name = byId(id)?.name ?? id;
    installJob.value = { id, name, progress: { stage: "downloading", received: 0 }, finished: false };
    try {
      await repositories.services.install(id, (p) => {
        if (installJob.value?.id === id) installJob.value.progress = p;
      });
      activity.record("success", `${name} installed`);
      notify("success", `${name} installed`);
      installJob.value = { ...installJob.value, finished: true };
    } catch (e) {
      activity.record("error", `${name} install failed`);
      installJob.value = { ...installJob.value, finished: true, error: toMessage(e) };
    } finally {
      await load();
    }
  }

  /** Service whose install is awaiting the user's confirmation (dialog lives in AppLayout). */
  const installPrompt = ref<string | undefined>();
  const requestInstall = (id: string) => {
    if (!installJob.value || installJob.value.finished) installPrompt.value = id;
  };

  function dismissInstall() {
    if (installJob.value?.finished) installJob.value = undefined;
  }

  async function uninstall(id: string): Promise<boolean> {
    const name = byId(id)?.name ?? id;
    setOp(id, "stopping");
    try {
      await repositories.services.uninstall(id);
      activity.record("info", `${name} uninstalled`);
      notify("success", `${name} uninstalled`);
      return true;
    } catch (e) {
      activity.record("error", `${name} could not be uninstalled`);
      notify("error", `${name} could not be uninstalled: ${toMessage(e)}`);
      return false;
    } finally {
      await load();
      setOp(id, undefined);
    }
  }

  const readLogs = (id: string) => repositories.services.logs(id);

  async function reveal(path: string | undefined) {
    if (!path) return;
    try {
      await repositories.services.reveal(path);
    } catch (e) {
      notify("error", `Could not open the folder: ${toMessage(e)}`);
    }
  }

  // Live updates: the backend emits an event when any service starts, stops or crashes.
  // A slow refresh remains as a safety net (e.g. a missed event while the window was hidden).
  const FALLBACK_MS = 30_000;
  let timer: number | undefined;
  let unlisten: (() => void) | undefined;
  let live = false;

  let launched = false;
  /** Once per app launch: start the services chosen in Settings > Startup (in dependency order). */
  async function startOnLaunch() {
    if (launched) return;
    launched = true;
    const wanted = [...settings.autoStart];
    if (wanted.length === 0) return;
    await load(); // need the real state before deciding what is already running
    await runAll("start", wanted);
  }

  async function startLive() {
    if (live) return;
    live = true;
    const off = await repositories.services.subscribe(() => {
      // Our own start/stop calls reload when they finish; skip the echo while one is in flight.
      if (!busy.value) void load();
    });
    if (!live) return off(); // stopLive ran while we were subscribing
    unlisten = off;
    timer = window.setInterval(() => {
      if (!document.hidden && !busy.value) void load();
    }, FALLBACK_MS);
  }
  function stopLive() {
    live = false;
    unlisten?.();
    unlisten = undefined;
    if (timer !== undefined) window.clearInterval(timer);
    timer = undefined;
  }

  return {
    services, loading, loadError, ops, bulk, installed, runningCount, busy, phpServices, installedPhp, overviewServices,
    byId, webServer, switchWebServer, load, start, stop, restart, install, installJob, installPrompt, requestInstall, dismissInstall, uninstall, readLogs, reveal,
    startOnLaunch, startAll: () => runAll("start"), stopAll: () => runAll("stop"),
    startLive, stopLive,
  };
});
