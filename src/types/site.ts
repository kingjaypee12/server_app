/** Mirrors the Rust `SiteKind` (laravel | static | spa | proxy | php), plus `unknown` for safety. */
export type SiteType = "laravel" | "static" | "spa" | "proxy" | "php" | "unknown";

export type SiteStatus =
  | "configured"
  | "starting"
  | "online"
  | "stopped"
  | "error"
  | "needs_attention";

export interface SiteSummary {
  /** The domain doubles as the id: the backend keys sites by domain. */
  id: string;
  name: string;
  domain: string;
  /** Project folder (empty for dev-server proxy sites). */
  rootPath: string;
  type: SiteType;
  status: SiteStatus;
  phpVersion?: string;
  httpsEnabled: boolean;
  /** PHP service id this site uses (Laravel and PHP sites); undefined means the default version. */
  phpId?: string;
  /** Dev-server port for `proxy` sites. */
  port?: number;
  /** Command that starts the dev server of a `proxy` site; unset means `npm run dev`. */
  devCommand?: string;
  lastOpenedAt?: string;
  message?: string;
}
