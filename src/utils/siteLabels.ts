import type { SiteType } from "../types/site";

export const SITE_TYPE_LABELS: Record<SiteType, string> = {
  laravel: "Laravel",
  static: "Static",
  spa: "SPA build",
  proxy: "Dev server",
  php: "PHP / WordPress",
  unknown: "Site",
};

/** Folder Caddy serves for a site, mirroring the Rust `Site::docroot`. */
export function webRoot(type: SiteType, rootPath: string): string {
  if (!rootPath) return "";
  return type === "laravel" ? `${rootPath.replace(/[\\/]+$/, "")}\\public` : rootPath;
}

/** Mirrors Rust `is_valid_domain` so the wizard can warn before the backend would refuse. */
export function domainError(domain: string): string | undefined {
  if (!domain) return "Enter a domain";
  if (!domain.endsWith(".test")) return "Must end in .test (for example blog.test)";
  const labels = domain.split(".");
  const ok = labels.every((l) => l.length > 0 && l.length <= 63 && /^[a-z0-9]([a-z0-9-]*[a-z0-9])?$/.test(l));
  return ok ? undefined : "Use lowercase letters, numbers and hyphens only";
}

/** "My Blog" -> "my-blog". Used to suggest a domain from a project name. */
export function slugify(name: string): string {
  return name.trim().toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "");
}
