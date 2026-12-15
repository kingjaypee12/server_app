/** Lifecycle state of a managed service. A typed value, not a boolean (spec section 6). */
export type ServiceStatus =
  | "not_installed"
  | "installing"
  | "installed"
  | "starting"
  | "running"
  | "stopping"
  | "stopped"
  | "updating"
  | "error";

export interface ServiceSummary {
  id: string;
  name: string;
  description: string;
  status: ServiceStatus;
  installedVersions: string[];
  activeVersion?: string;
  /** Catalog version that Install would fetch (shown while not installed). */
  availableVersion?: string;
  ports: number[];
  /** Local address of a web page for this service (Mailpit's inbox), when it has one. */
  webUrl?: string;
  message?: string;
  lastChangedAt?: string;
  /** Where the package is downloaded from (host only is shown in the install dialog). */
  sourceUrl?: string;
  /** False when the catalog has no checksum for this package, so the download can't be verified. */
  hasChecksum?: boolean;
  exePath?: string;
  dataDir?: string;
  configPath?: string;
  logPath?: string;
}

/** Progress of one package install, as reported by the backend. */
export type InstallStage = "downloading" | "verifying" | "extracting" | "done";

export interface InstallProgress {
  stage: InstallStage;
  received: number;
  /** Undefined when the server did not announce a size; then no percentage is shown. */
  total?: number;
}
