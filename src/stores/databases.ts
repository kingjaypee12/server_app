import { defineStore } from "pinia";
import { ref } from "vue";
import { useNotifications } from "../composables/useNotifications";
import { repositories } from "../services/repositories";
import { toMessage } from "../services/tauri/commands";
import type { DatabaseBackup, ImportProgress } from "../services/repositories/types";
import { useActivityStore } from "./activity";

/** MariaDB databases. Only meaningful while MariaDB runs; the backend refuses otherwise and we show that reason. */
export const useDatabasesStore = defineStore("databases", () => {
  const names = ref<string[]>([]);
  const loading = ref(false);
  const error = ref<string | undefined>();
  const creating = ref(false);
  const sizes = ref<Record<string, number>>({});

  const { notify } = useNotifications();
  const activity = useActivityStore();

  async function load() {
    loading.value = true;
    try {
      names.value = await repositories.databases.list();
      error.value = undefined;
      // Sizes are a nicety: a failure here must not hide the list.
      sizes.value = await repositories.databases.sizes().catch(() => ({}));
    } catch (e) {
      names.value = [];
      error.value = toMessage(e);
    } finally {
      loading.value = false;
    }
  }

  /** Returns an error message on failure so the form can show it inline. */
  async function create(name: string): Promise<string | undefined> {
    creating.value = true;
    try {
      await repositories.databases.create(name);
      activity.record("success", `Database ${name} created`);
      notify("success", `Database ${name} created`);
      await load();
      return undefined;
    } catch (e) {
      return toMessage(e);
    } finally {
      creating.value = false;
    }
  }

  // PostgreSQL has its own list (no backups or import yet).
  const pgNames = ref<string[]>([]);
  const pgLoading = ref(false);
  const pgError = ref<string | undefined>();
  const pgCreating = ref(false);
  const pgSizes = ref<Record<string, number>>({});

  async function loadPg() {
    pgLoading.value = true;
    try {
      pgNames.value = await repositories.databases.listPostgres();
      pgError.value = undefined;
      pgSizes.value = await repositories.databases.postgresSizes().catch(() => ({}));
    } catch (e) {
      pgNames.value = [];
      pgError.value = toMessage(e);
    } finally {
      pgLoading.value = false;
    }
  }

  /** Returns an error message on failure so the form can show it inline. */
  async function createPg(name: string): Promise<string | undefined> {
    pgCreating.value = true;
    try {
      await repositories.databases.createPostgres(name);
      activity.record("success", `PostgreSQL database ${name} created`);
      notify("success", `PostgreSQL database ${name} created`);
      await loadPg();
      return undefined;
    } catch (e) {
      return toMessage(e);
    } finally {
      pgCreating.value = false;
    }
  }

  const backups = ref<DatabaseBackup[]>([]);
  /** Name of the database or backup file being worked on, to show a spinner on that row. */
  const busy = ref<string | undefined>();

  async function loadBackups() {
    try {
      backups.value = await repositories.databases.listBackups();
    } catch (e) {
      notify("error", `Could not list backups: ${toMessage(e)}`);
    }
  }

  /** Run one backup/restore/import action: busy flag, notifications, activity log. Returns success. */
  async function run(key: string, doing: string, done: string, action: () => Promise<unknown>): Promise<boolean> {
    if (busy.value) return false;
    busy.value = key;
    try {
      await action();
      activity.record("success", done);
      notify("success", done);
      return true;
    } catch (e) {
      activity.record("error", `${doing} failed`);
      notify("error", `${doing} failed: ${toMessage(e)}`);
      return false;
    } finally {
      busy.value = undefined;
    }
  }

  async function backup(database: string) {
    const ok = await run(database, `Backing up ${database}`, `Backed up ${database}`, () =>
      repositories.databases.backup(database),
    );
    if (ok) await loadBackups();
  }

  /** 0-100 while a restore or import runs, otherwise undefined. */
  const percent = ref<number | undefined>();
  const onProgress = (p: ImportProgress) => {
    percent.value = p.totalBytes > 0 ? Math.min(100, Math.floor((p.sentBytes / p.totalBytes) * 100)) : undefined;
  };

  async function restore(file: string, database: string) {
    percent.value = 0;
    const ok = await run(file, `Restoring ${database}`, `Restored ${database} from ${file}`, () =>
      repositories.databases.restore(file, database, onProgress),
    );
    percent.value = undefined;
    if (ok) await load();
  }

  async function importFile(path: string, database: string): Promise<boolean> {
    percent.value = 0;
    const ok = await run("import", `Importing into ${database}`, `Imported file into ${database}`, () =>
      repositories.databases.importFile(path, database, onProgress),
    );
    percent.value = undefined;
    if (ok) await load();
    return ok;
  }

  async function removeBackup(file: string) {
    const ok = await run(file, `Deleting ${file}`, `Deleted ${file}`, () => repositories.databases.removeBackup(file));
    if (ok) await loadBackups();
  }

  return { names, sizes, pgSizes, loading, error, creating, pgNames, pgLoading, pgError, pgCreating, loadPg, createPg, backups, busy, percent, load, create, loadBackups, backup, restore, importFile, removeBackup };
});
