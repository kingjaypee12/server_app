import { defineStore } from "pinia";
import { ref, watch } from "vue";
import { repositories } from "../services/repositories";

const KEY = "serverapp.settings";

export type WebServerId = "caddy" | "nginx" | "apache";
export const WEB_SERVERS: { id: WebServerId; label: string }[] = [
  { id: "caddy", label: "Caddy" },
  { id: "nginx", label: "Nginx" },
  { id: "apache", label: "Apache" },
];

interface Saved {
  confirmStopAll: boolean;
  closeToTray: boolean;
  webServer: WebServerId;
  /** Service ids to start when ServerApp opens. */
  autoStart: string[];
  /** Look for a new ServerApp version at launch and every few hours. */
  autoUpdateCheck: boolean;
}
const DEFAULTS: Saved = { confirmStopAll: true, closeToTray: false, webServer: "caddy", autoStart: [], autoUpdateCheck: true };

// localStorage can be unavailable or hold junk, so every access is guarded.
function read(): Saved {
  try {
    const parsed = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    return { ...DEFAULTS, ...(parsed && typeof parsed === "object" ? parsed : {}) };
  } catch {
    return { ...DEFAULTS };
  }
}

/** Only settings that actually change behaviour live here. Anything the backend cannot do yet is not stored. */
export const useSettingsStore = defineStore("settings", () => {
  const initial = read();
  const confirmStopAll = ref(initial.confirmStopAll === true);
  const closeToTray = ref(initial.closeToTray === true);
  const autoUpdateCheck = ref(initial.autoUpdateCheck !== false);
  // Which web server Start All uses. Caddy unless the saved value is one we know.
  const webServer = ref<WebServerId>(WEB_SERVERS.some((w) => w.id === initial.webServer) ? initial.webServer : "caddy");

  // Only ids that look like service ids; anything else in a damaged saved value is dropped.
  const autoStart = ref<string[]>(
    Array.isArray(initial.autoStart) ? initial.autoStart.filter((id): id is string => typeof id === "string" && /^[a-z0-9]+$/.test(id)) : [],
  );

  function setAutoStart(id: string, on: boolean, webServerIds: string[] = []) {
    const next = new Set(autoStart.value);
    if (on) {
      // Only one web server can hold ports 80 and 443, so picking one clears the others.
      if (webServerIds.includes(id)) webServerIds.forEach((w) => next.delete(w));
      next.add(id);
    } else {
      next.delete(id);
    }
    autoStart.value = [...next];
  }

  function save() {
    try {
      localStorage.setItem(
        KEY,
        JSON.stringify({ confirmStopAll: confirmStopAll.value, closeToTray: closeToTray.value, webServer: webServer.value, autoStart: autoStart.value, autoUpdateCheck: autoUpdateCheck.value }),
      );
    } catch {
      /* a convenience only; fine to lose */
    }
  }
  watch([confirmStopAll, webServer, autoStart, autoUpdateCheck], save);

  // The backend decides what closing the window does, so it must be told at startup and on change.
  const pushTray = () => void repositories.system.setCloseToTray(closeToTray.value).catch(() => {});
  pushTray();
  watch(closeToTray, () => {
    save();
    pushTray();
  });

  return { confirmStopAll, closeToTray, webServer, autoStart, autoUpdateCheck, setAutoStart };
});
