import { isTauri } from "../tauri/commands";
import { mockRepositories } from "./mockRepositories";
import { tauriRepositories } from "./tauriRepositories";
import type { Repositories } from "./types";

/**
 * Inside the desktop app we always use the real backend.
 * In a plain browser there is no backend, so fall back to mock data (and say so in the UI).
 */
export const repositories: Repositories = isTauri() ? tauriRepositories : mockRepositories;
export const usingMockData = repositories.source === "mock";
