export type ActivitySeverity = "info" | "success" | "warning" | "error";

/** A meaningful event recorded after the backend confirmed (or refused) an action. */
export interface ActivityEvent {
  id: string;
  /** ISO timestamp. */
  at: string;
  severity: ActivitySeverity;
  message: string;
}

export interface IssueAction {
  label: string;
  /** Route to open. */
  to?: string;
  /** Or a function to run (e.g. retry). */
  run?: () => void;
}

/** An actionable problem shown in the dashboard's Attention panel. */
export interface Issue {
  id: string;
  severity: "warning" | "error";
  title: string;
  detail?: string;
  actions: IssueAction[];
}
