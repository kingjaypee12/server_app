/**
 * What the agents know about ServerApp and what they can do with it. They go through the same
 * stores as the buttons on the Services and Sites pages, so the rest of the app stays in step.
 */
import { repositories } from "../services/repositories";
import type { NewSite } from "../services/repositories/types";
import { commands, toMessage } from "../services/tauri/commands";
import { devCommandLine } from "../utils/devServer";
import { DEFAULT_PHP } from "../utils/php";
import { useServicesStore } from "./services";
import { useSitesStore } from "./sites";
import { useTerminalsStore } from "./terminals";

/** Told to every agent, so none of them thinks it is working in a bare folder. */
export const APP_CONTEXT =
  "You work inside ServerApp, a local development manager on the user's Windows PC. It runs the web server (Caddy, Nginx or Apache), " +
  "PHP versions, MariaDB, PostgreSQL, Redis and other services, and serves each project as a site at https://<name>.test. " +
  "A site's kind is laravel, php (e.g. WordPress), static, spa (built front end) or proxy (a dev server such as npm run dev on a port).";

export const APP_HELP = [
  '{"action":"app_status"}  (ServerApp\'s services and sites, and whether they are running)',
  '{"action":"run_site","domain":"blog.test"}  (starts what that site needs, including its dev server)',
  '{"action":"dev_output","domain":"blog.test"}  (what the site\'s dev server has printed)',
  '{"action":"site_log","domain":"blog.test","source":"access|laravel|wordpress"}',
  '{"action":"start_service","id":"mariadb"}  (also restart_service and stop_service)',
  '{"action":"add_site","domain":"blog.test","kind":"laravel|php|static|spa|proxy","path":"D:\\\\projects\\\\blog","port":5173}  (port only for proxy)',
  '{"action":"create_database","name":"blog"}  (MariaDB)',
].join("\n");

export const APP_ACTIONS = new Set(["app_status", "run_site", "dev_output", "site_log", "start_service", "restart_service", "stop_service", "add_site", "create_database"]);

const MAX_LOG = 3000;
const pause = (ms: number) => new Promise((r) => setTimeout(r, ms));

export interface AppAccess {
  /** The user lets agents manage and run things without asking each time. */
  auto: boolean;
  ask: (detail: string) => Promise<boolean>;
}

async function refresh() {
  const services = useServicesStore();
  const sites = useSitesStore();
  await Promise.all([services.load(), sites.load()]);
  return { services, sites, terminals: useTerminalsStore() };
}

/** The last lines on a dev server's terminal. */
function devOutput(domain: string): string {
  const tab = useTerminalsStore().tabs.filter((t) => t.domain === domain && t.command).pop();
  if (!tab) return "No dev server has been started for that site in ServerApp.";
  const buffer = tab.term.buffer.active;
  const lines: string[] = [];
  for (let i = Math.max(0, buffer.length - 60); i < buffer.length; i++) lines.push(buffer.getLine(i)?.translateToString(true) ?? "");
  const text = lines.join("\n").trim() || "(nothing printed yet)";
  return `${tab.exited ? "The dev server has stopped." : "The dev server terminal is open."}\n${text.slice(-MAX_LOG)}`;
}

async function status(): Promise<string> {
  const { services, sites, terminals } = await refresh();
  const service = services.services.filter((s) => s.status !== "not_installed").map((s) => `${s.id}: ${s.name}, ${s.status}`);
  const site = sites.sites.map((s) => {
    const dev = s.type === "proxy" ? `, port ${s.port}, dev server ${terminals.tabs.some((t) => t.domain === s.domain && t.command && !t.exited) ? "started here" : "not started here"}` : "";
    return `${s.domain}: ${s.type}, ${s.status}${s.message ? ` (${s.message})` : ""}${s.rootPath ? `, folder ${s.rootPath}` : ""}${dev}`;
  });
  return `Services:\n${service.join("\n") || "(none installed)"}\nSites:\n${site.join("\n") || "(none)"}`;
}

export async function runAppAction(act: Record<string, unknown>, access: AppAccess): Promise<string> {
  const kind = String(act.action);
  const domain = String(act.domain ?? "").trim().toLowerCase();
  const allowed = async (detail: string) => access.auto || (await access.ask(detail));
  try {
    if (kind === "app_status") return await status();
    if (kind === "dev_output") return devOutput(domain);
    if (kind === "site_log") {
      const source = act.source === "laravel" || act.source === "wordpress" ? act.source : "access";
      const { text } = await commands.siteLog(domain, source);
      return text.trim().slice(-MAX_LOG) || "(the log is empty)";
    }

    const { services, sites, terminals } = await refresh();

    if (kind === "start_service" || kind === "restart_service" || kind === "stop_service") {
      const service = services.byId(String(act.id ?? ""));
      if (!service || service.status === "not_installed") return `ERROR: no installed service '${String(act.id)}'. Use app_status.`;
      const verb = kind.replace("_service", "") as "start" | "stop" | "restart";
      if (!(await allowed(`${verb} ${service.name}`))) return "DENIED by user";
      const ok = await services[verb](service.id);
      return ok ? `Done: ${verb} ${service.name}` : `ERROR: could not ${verb} ${service.name}. ${services.byId(service.id)?.message ?? ""}`;
    }

    if (kind === "run_site") {
      const site = sites.sites.find((s) => s.domain === domain);
      if (!site) return `ERROR: no site '${domain}'. Use app_status.`;
      const dev = site.type === "proxy" && site.rootPath ? devCommandLine(site) : undefined;
      if (!(await allowed(`run ${site.domain}${dev ? ` with: ${dev}` : ""}`))) return "DENIED by user";
      const needed = [services.webServer?.id];
      if (site.type === "laravel" || site.type === "php" || site.phpVersion) needed.push(site.phpId ?? DEFAULT_PHP);
      for (const id of needed) {
        const service = id ? services.byId(id) : undefined;
        if (!service || service.status === "running") continue;
        if (!(await services.start(service.id))) return `ERROR: could not start ${service.name}. ${services.byId(service.id)?.message ?? ""}`;
      }
      if (!dev) return `${site.domain} is being served at https://${site.domain}`;
      await terminals.openTab(site.domain, dev);
      await pause(6000); // give it time to print an address or an error
      return `Started "${dev}" for https://${site.domain}.\n${devOutput(site.domain)}`;
    }

    if (kind === "add_site") {
      const type = String(act.kind ?? "") as NewSite["type"];
      if (!["laravel", "php", "static", "spa", "proxy"].includes(type)) return "ERROR: kind must be laravel, php, static, spa or proxy";
      const port = Number(act.port) || undefined;
      const site: NewSite = { domain, type, rootPath: String(act.path ?? "").trim(), port: type === "proxy" ? port : undefined };
      if (!(await allowed(`add the site ${domain} (${type}${port ? `, port ${port}` : ""}) for ${site.rootPath}`))) return "DENIED by user";
      await sites.add(site);
      return `Added https://${domain}. Use run_site to start it.`;
    }

    if (kind === "create_database") {
      const name = String(act.name ?? "").trim();
      if (!(await allowed(`create the database ${name}`))) return "DENIED by user";
      await repositories.databases.create(name);
      return `Created the database ${name}`;
    }

    return `ERROR: unknown action '${kind}'`;
  } catch (e) {
    return `ERROR: ${toMessage(e)}`;
  }
}
