import { check, type Update } from "@tauri-apps/plugin-updater";
import { defineStore } from "pinia";
import { computed, ref, shallowRef } from "vue";
import { useNotifications } from "../composables/useNotifications";
import { isTauri, toMessage } from "../services/tauri/commands";
import { useActivityStore } from "./activity";
import { useServicesStore } from "./services";
import { useSettingsStore } from "./settings";

export type UpdateState = "idle" | "checking" | "uptodate" | "available" | "downloading" | "installing" | "error";

const FIRST_CHECK_MS = 8_000;
const CHECK_EVERY_MS = 6 * 60 * 60 * 1000;

/**
 * Updates from GitHub Releases. The updater verifies the signature of every download against the public key
 * in tauri.conf.json, so a tampered file is refused. Installing stops the services first (the installer
 * replaces the running app), then Windows restarts the app by itself.
 */
export const useUpdaterStore = defineStore("updater", () => {
  const settings = useSettingsStore();
  const services = useServicesStore();
  const activity = useActivityStore();
  const { notify } = useNotifications();

  /** The updater only exists inside the desktop app. */
  const supported = isTauri();
  const state = ref<UpdateState>("idle");
  const version = ref<string | undefined>();
  const notes = ref<string | undefined>();
  const error = ref<string | undefined>();
  const lastChecked = ref<Date | undefined>();
  /** Bytes received and the total, when the server announces one. */
  const received = ref(0);
  const total = ref<number | undefined>();
  // The Update object holds a native handle: keep it out of Vue's deep reactivity.
  const pending = shallowRef<Update | undefined>();

  const available = computed(() => state.value === "available" || state.value === "downloading" || state.value === "installing");
  const busy = computed(() => state.value === "checking" || state.value === "downloading" || state.value === "installing");
  const percent = computed(() => (total.value ? Math.min(100, Math.floor((received.value / total.value) * 100)) : undefined));

  /**
   * Ask GitHub whether a newer version exists. `manual` checks report "up to date" and errors; automatic
   * ones stay silent unless something is found, so a missing connection never nags.
   */
  async function checkNow(manual = false) {
    if (!supported || busy.value) return;
    state.value = "checking";
    error.value = undefined;
    try {
      const update = await check();
      lastChecked.value = new Date();
      if (update) {
        pending.value = update;
        version.value = update.version;
        notes.value = update.body?.trim() || undefined;
        state.value = "available";
        if (!manual) notify("info", `ServerApp ${update.version} is available. Open Settings > Updates to install it.`, 8000);
      } else {
        pending.value = undefined;
        state.value = "uptodate";
      }
    } catch (e) {
      state.value = "error";
      error.value = toMessage(e);
      if (!manual) state.value = "idle"; // a failed background check is not worth showing
    }
  }

  /** Download, stop the services, then run the installer. The app closes and comes back by itself. */
  async function install() {
    const update = pending.value;
    if (!update || state.value !== "available") return;
    received.value = 0;
    total.value = undefined;
    state.value = "downloading";
    error.value = undefined;
    try {
      await update.download((e) => {
        if (e.event === "Started") total.value = e.data.contentLength;
        else if (e.event === "Progress") received.value += e.data.chunkLength;
      });
      state.value = "installing";
      // The installer replaces the running program, so stop the services cleanly (databases flush) first.
      await services.stopAll();
      activity.record("info", `Installing ServerApp ${update.version}`);
      await update.install();
    } catch (e) {
      state.value = "available";
      error.value = toMessage(e);
      activity.record("error", "Update failed");
      notify("error", `Update failed: ${error.value}`);
    }
  }

  let timer: number | undefined;
  /** Check shortly after launch, then every few hours while the app stays open (if the user allows it). */
  function startAutoCheck() {
    if (!supported || timer !== undefined) return;
    const run = () => {
      if (settings.autoUpdateCheck) void checkNow(false);
    };
    timer = window.setTimeout(() => {
      run();
      timer = window.setInterval(run, CHECK_EVERY_MS);
    }, FIRST_CHECK_MS);
  }

  return { supported, state, version, notes, error, lastChecked, received, total, percent, available, busy, checkNow, install, startAutoCheck };
});
