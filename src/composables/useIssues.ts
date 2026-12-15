import { computed } from "vue";
import { useServicesStore } from "../stores/services";
import { useSitesStore } from "../stores/sites";
import type { Issue } from "../types/activity";
import { DEFAULT_PHP } from "../utils/php";

/** Actionable problems only, derived from real store state. Empty when all is well. */
export function useIssues() {
  const servicesStore = useServicesStore();
  const sitesStore = useSitesStore();

  const issues = computed<Issue[]>(() => {
    const list: Issue[] = [];

    if (servicesStore.loadError) {
      list.push({
        id: "services-load",
        severity: "error",
        title: "Could not read service status",
        detail: servicesStore.loadError,
        actions: [{ label: "Retry", run: () => void servicesStore.load() }],
      });
    }

    for (const s of servicesStore.services) {
      if (s.status !== "error") continue;
      list.push({
        id: `service-${s.id}`,
        severity: "error",
        title: `${s.name} failed to start`,
        detail: s.message,
        actions: [
          { label: "Retry", run: () => void servicesStore.start(s.id) },
          { label: "View logs", to: "/logs" },
        ],
      });
    }

    // One issue per missing dependency, not one per site.
    // Sites may use different PHP versions, so group the waiting sites by the version they need.
    const waitingOnPhp = sitesStore.sites.filter(
      (site) => site.status === "needs_attention" && site.message?.startsWith("PHP"),
    );
    for (const id of new Set(waitingOnPhp.map((s) => s.phpId ?? DEFAULT_PHP))) {
      const php = servicesStore.byId(id);
      if (!php) continue;
      const count = waitingOnPhp.filter((s) => (s.phpId ?? DEFAULT_PHP) === id).length;
      const label = php.name.replace(/ \(FastCGI\)$/, "");
      const canStart = php.status === "stopped";
      list.push({
        id: `php-needed-${id}`,
        severity: "warning",
        title: `${label} is ${php.status === "not_installed" ? "not installed" : "not running"}`,
        detail: `${count} Laravel site${count === 1 ? "" : "s"} can't load until ${label} is running.`,
        actions: canStart
          ? [{ label: `Start ${label}`, run: () => void servicesStore.start(id) }]
          : [{ label: `Install ${label}`, run: () => servicesStore.requestInstall(id) }],
      });
    }

    return list;
  });

  return { issues };
}
