import type { SiteSummary } from "../types/site";

export const DEFAULT_DEV_COMMAND = "npm run dev";

/**
 * The line typed into a terminal to start a dev-server site's server.
 * The port in the site settings is what the web server proxies to, so the dev server has to listen there.
 * Many tools (Nuxt, Next, Bun, Express) read PORT-style environment variables; tools that only take a flag
 * (Vite) can use `{port}` in the run command, e.g. `npm run dev -- --port {port}`.
 */
export function devCommandLine(s: Pick<SiteSummary, "devCommand" | "port">): string {
  const command = (s.devCommand || DEFAULT_DEV_COMMAND).replace(/\{port\}/g, String(s.port ?? ""));
  if (!s.port) return command;
  return `$env:PORT='${s.port}'; $env:NITRO_PORT='${s.port}'; $env:NUXT_PORT='${s.port}'; ${command}`;
}
