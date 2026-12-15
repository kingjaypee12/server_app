<script setup lang="ts">
import { computed, ref, watch } from "vue";
import BaseButton from "../common/BaseButton.vue";
import ProgressBar from "../common/ProgressBar.vue";
import { repositories } from "../../services/repositories";
import { useDatabasesStore } from "../../stores/databases";

/** Import a .sql dump (for example one exported from MySQL) from anywhere on disk into a database. */
const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ close: [] }>();

const dbs = useDatabasesStore();
const dialog = ref<HTMLDialogElement | null>(null);
const path = ref("");
const database = ref("");

watch(
  () => props.open,
  (open) => {
    const el = dialog.value;
    if (!el) return;
    if (open && !el.open) {
      path.value = "";
      database.value = "";
      el.showModal();
    }
    if (!open && el.open) el.close();
  },
);

/** `C:\dumps\My Shop-2024.sql` -> `my_shop_2024`: a valid database name to suggest. */
function suggestName(file: string): string {
  const base = file.split(/[\\/]/).pop() ?? "";
  return base.replace(/\.[^.]*$/, "").toLowerCase().replace(/[^a-z0-9_]+/g, "_").replace(/^_+|_+$/g, "").slice(0, 64);
}

async function choose() {
  const picked = await repositories.databases.pickSqlFile();
  if (!picked) return;
  path.value = picked;
  if (!database.value) database.value = suggestName(picked);
}

const validName = computed(() => /^[A-Za-z0-9_]{1,64}$/.test(database.value));
const exists = computed(() => dbs.names.includes(database.value));
const canImport = computed(() => path.value !== "" && validName.value && !dbs.busy);

async function submit() {
  if (!canImport.value) return;
  if (await dbs.importFile(path.value, database.value)) emit("close");
}
</script>

<template>
  <dialog
    ref="dialog"
    class="m-auto w-[min(30rem,92vw)] rounded-card border border-border-subtle bg-panel-bg p-0 text-text-primary backdrop:bg-black/60"
    @cancel.prevent="dbs.busy !== 'import' && emit('close')"
  >
    <form @submit.prevent="submit">
      <div class="p-5">
        <h2 class="text-base font-semibold">Import a .sql file</h2>
        <p class="mt-1 text-[13px] text-text-secondary">
          Choose a dump exported from MySQL or MariaDB (for example from phpMyAdmin or mysqldump).
        </p>

        <div class="mt-4 flex items-center gap-2">
          <BaseButton type="button" @click="choose">Choose file…</BaseButton>
          <code class="min-w-0 flex-1 truncate font-mono text-xs text-text-secondary" :title="path">{{ path || "No file chosen" }}</code>
        </div>

        <label for="import-db" class="mt-4 block text-[13px] text-text-secondary">Import into database</label>
        <input
          id="import-db"
          v-model="database"
          type="text"
          autocomplete="off"
          spellcheck="false"
          placeholder="database_name"
          class="mt-1 h-8 w-full rounded-control border border-border-strong bg-app-bg px-2.5 font-mono text-xs text-text-primary"
        />
        <p v-if="database && !validName" class="mt-1 text-xs text-danger">Use letters, numbers and underscores only (max 64).</p>
        <p v-else-if="exists" class="mt-1 text-xs text-warning">
          This database already exists. Tables in the file replace tables with the same name; other tables are kept.
        </p>
        <p v-else-if="database" class="mt-1 text-xs text-text-secondary">The database will be created.</p>

        <div v-if="dbs.busy === 'import'" class="mt-4">
          <ProgressBar :percent="dbs.percent" label="Importing" />
          <p class="mt-1.5 text-xs text-text-secondary">
            Importing{{ dbs.percent !== undefined ? ` ${dbs.percent}%` : "" }}. Large files can take a few minutes. Keep this window open.
          </p>
        </div>
      </div>
      <div class="flex justify-end gap-2 border-t border-border-subtle px-5 py-3">
        <BaseButton type="button" :disabled="dbs.busy === 'import'" @click="emit('close')">Cancel</BaseButton>
        <BaseButton type="submit" variant="primary" :loading="dbs.busy === 'import'" :disabled="!canImport">Import</BaseButton>
      </div>
    </form>
  </dialog>
</template>
