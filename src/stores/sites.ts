import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { repositories } from "../services/repositories";
import type { NewSite } from "../services/repositories/types";
import { openExternal, toMessage } from "../services/tauri/commands";
import type { SiteSummary } from "../types/site";
import { useNotifications } from "../composables/useNotifications";
import { DEFAULT_PHP } from "../utils/php";
import { useServicesStore } from "./services";

const OPENED_KEY = "serverapp.lastOpened";

// localStorage can be unavailable or hold junk, so every access is guarded.
function readOpened(): Record<string, string> {
  try {
    const parsed = JSON.parse(localStorage.getItem(OPENED_KEY) ?? "{}");
    return parsed && typeof parsed === "object" ? parsed : {};
  } catch {
    return {};
  }
}

export const useSitesStore = defineStore("sites", () => {
  const raw = ref<SiteSummary[]>([]);
  const loading = ref(true);
  const loadError = ref<string | undefined>();
  const lastOpened = ref<Record<string, string>>(readOpened());

  const servicesStore = useServicesStore();
  const { notify } = useNotifications();

  /**
   * The backend stores sites but does not report whether they are reachable, so
   * status is derived from the REAL state of the services a site depends on.
   */
  const sites = computed<SiteSummary[]>(() =>
    raw.value.map((site) => {
      const web = servicesStore.webServer;
      const webName = web?.name ?? "Web server";
      // Each Laravel site can use its own PHP version; the default one otherwise.
      const php = servicesStore.byId(site.phpId ?? DEFAULT_PHP);
      // Laravel and PHP sites always need PHP; a static site only does when it has picked a version.
      const usesPhp = site.type === "laravel" || site.type === "php" || (site.type === "static" && !!site.phpId);
      const phpLabel = php ? php.name.replace(/ \(FastCGI\)$/, "") : "PHP";
      const base: SiteSummary = {
        ...site,
        lastOpenedAt: lastOpened.value[site.id],
        phpVersion: usesPhp ? php?.activeVersion : undefined,
      };

      if (!web || web.status === "not_installed")
        return { ...base, status: "needs_attention", message: `${webName} is not installed` };
      if (web.status === "error")
        return { ...base, status: "error", message: `${webName} failed to start` };
      if (web.status === "starting") return { ...base, status: "starting" };
      if (web.status !== "running")
        return { ...base, status: "stopped", message: `${webName} is not running` };
      if (usesPhp && php?.status !== "running") {
        const why = !php || php.status === "not_installed" ? `${phpLabel} is not installed` : `${phpLabel} is not running`;
        return { ...base, status: "needs_attention", message: why };
      }
      return { ...base, status: "online" };
    }),
  );

  const onlineCount = computed(() => sites.value.filter((s) => s.status === "online").length);

  /** Most recently opened first; never-opened sites follow, newest added first. */
  const recent = computed(() =>
    sites.value
      .map((s, index) => ({ s, index }))
      .sort((a, b) => {
        const ta = a.s.lastOpenedAt ?? "";
        const tb = b.s.lastOpenedAt ?? "";
        if (ta !== tb) return ta < tb ? 1 : -1;
        return b.index - a.index;
      })
      .map((x) => x.s),
  );

  async function load() {
    try {
      raw.value = await repositories.sites.list();
      loadError.value = undefined;
    } catch (e) {
      loadError.value = toMessage(e);
    } finally {
      loading.value = false;
    }
  }

  async function open(site: SiteSummary) {
    try {
      await openExternal(`https://${site.domain}`);
      lastOpened.value = { ...lastOpened.value, [site.id]: new Date().toISOString() };
      try {
        localStorage.setItem(OPENED_KEY, JSON.stringify(lastOpened.value));
      } catch {
        /* a per-viewer convenience only; fine to lose */
      }
    } catch (e) {
      notify("error", `Could not open ${site.domain}: ${toMessage(e)}`);
    }
  }

  async function openTerminal(site: SiteSummary) {
    try {
      await repositories.sites.openTerminal(site.domain);
    } catch (e) {
      notify("error", `Could not open a terminal for ${site.domain}: ${toMessage(e)}`);
    }
  }

  /** Throws the backend's message so the wizard can show it against the failed stage. */
  async function add(site: NewSite) {
    await repositories.sites.add(site);
    await load();
  }

  /** Save changes to a site. Returns the error text on failure (shown inside the edit dialog), else undefined. */
  async function update(oldDomain: string, site: NewSite): Promise<string | undefined> {
    try {
      await repositories.sites.update(oldDomain, site);
      notify("success", `${site.domain} saved`);
      return undefined;
    } catch (e) {
      return toMessage(e);
    } finally {
      await load();
    }
  }

  async function remove(site: SiteSummary): Promise<boolean> {
    try {
      // Removes the registry entry, hosts line and Caddy route only. Project files are never touched.
      await repositories.sites.remove(site.domain);
      notify("success", `${site.domain} removed. Project files were not touched`);
      return true;
    } catch (e) {
      notify("error", `Could not remove ${site.domain}: ${toMessage(e)}`);
      return false;
    } finally {
      await load();
    }
  }

  /**
   * Switch a Laravel, PHP or static site to another PHP version. Reloads Caddy; Windows asks for nothing.
   * For Laravel the default version is stored as "unset"; a static site keeps it explicit, and "" turns PHP off.
   */
  async function setPhp(site: SiteSummary, php: string): Promise<boolean> {
    try {
      const stored = site.type === "static" ? php || undefined : php === DEFAULT_PHP ? undefined : php;
      await repositories.sites.setPhp(site.domain, stored);
      const label = php ? (servicesStore.byId(php)?.name.replace(/ \(FastCGI\)$/, "") ?? php) : "no PHP";
      notify("success", `${site.domain} now uses ${label}`);
      return true;
    } catch (e) {
      notify("error", `Could not change PHP for ${site.domain}: ${toMessage(e)}`);
      return false;
    } finally {
      await load();
    }
  }

  return { sites, loading, loadError, onlineCount, recent, load, open, openTerminal, add, update, remove, setPhp };
});
