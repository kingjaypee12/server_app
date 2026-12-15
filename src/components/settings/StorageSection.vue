<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { FolderInput, FolderOpen, RotateCcw } from "lucide-vue-next";
import BaseButton from "../common/BaseButton.vue";
import ConfirmDialog from "../common/ConfirmDialog.vue";
import CopyButton from "../common/CopyButton.vue";
import ErrorState from "../common/ErrorState.vue";
import LoadingState from "../common/LoadingState.vue";
import ProgressBar from "../common/ProgressBar.vue";
import { useNotifications } from "../../composables/useNotifications";
import { repositories } from "../../services/repositories";
import type { MoveProgress, StorageLocation } from "../../services/repositories/types";
import { toMessage } from "../../services/tauri/commands";
import { useServicesStore } from "../../stores/services";
import { formatBytes } from "../../utils/format";

const services = useServicesStore();
const { notify } = useNotifications();

const items = ref<StorageLocation[] | undefined>();
const loadError = ref<string | undefined>();
async function load() {
  loadError.value = undefined;
  try {
    items.value = await repositories.storage.list();
  } catch (e) {
    loadError.value = toMessage(e);
  }
}
onMounted(load);

/** Folder name used when the user picks a whole drive such as D:\ . */
const FOLDER_NAMES: Record<StorageLocation["key"], string> = {
  ollama: "ollama-models",
  mariadb: "mariadb-data",
  postgresql: "postgresql-data",
  packages: "programs",
};
/** What gets stopped, in plain words, for the confirmation. */
const STOPS: Record<StorageLocation["key"], string> = {
  ollama: "Ollama",
  mariadb: "MariaDB",
  postgresql: "PostgreSQL",
  packages: "All running services",
};

const pending = ref<{ loc: StorageLocation; dest: string } | undefined>();
const moving = ref<StorageLocation | undefined>();
const progress = ref<MoveProgress | undefined>();
const error = ref<string | undefined>();
const restartNeeded = ref(false);
const busy = computed(() => moving.value !== undefined || restartNeeded.value);

/** A bare drive root is not allowed as a destination, so put the data in a folder on it. */
function withSubfolder(picked: string, loc: StorageLocation): string {
  const trimmed = picked.replace(/[\\/]+$/, "");
  return /^[A-Za-z]:$/.test(trimmed) ? `${trimmed}\\ServerApp\\${FOLDER_NAMES[loc.key]}` : picked;
}

async function choose(loc: StorageLocation) {
  error.value = undefined;
  try {
    const picked = await repositories.sites.pickFolder();
    if (picked) pending.value = { loc, dest: withSubfolder(picked, loc) };
  } catch (e) {
    error.value = toMessage(e);
  }
}

function reset(loc: StorageLocation) {
  error.value = undefined;
  pending.value = { loc, dest: loc.defaultPath };
}

const percent = computed(() => {
  const p = progress.value;
  if (!p || p.totalBytes === 0) return p?.phase === "finishing" ? 100 : undefined;
  return Math.min(100, Math.floor((p.copiedBytes / p.totalBytes) * 100));
});

async function confirmMove() {
  const job = pending.value;
  pending.value = undefined;
  if (!job) return;
  moving.value = job.loc;
  progress.value = undefined;
  error.value = undefined;
  try {
    const r = await repositories.storage.move(job.loc.key, job.dest, (p) => (progress.value = p));
    restartNeeded.value = true;
    notify(
      r.oldRemoved ? "success" : "info",
      r.oldRemoved
        ? `${job.loc.label} moved. Restart ServerApp to use the new location.`
        : `${job.loc.label} moved, but the old folder could not be fully deleted. You can delete it yourself.`,
    );
  } catch (e) {
    error.value = toMessage(e);
  } finally {
    moving.value = undefined;
    progress.value = undefined;
    await services.load().catch(() => undefined);
    await load();
  }
}

async function restart() {
  try {
    await repositories.storage.restart();
  } catch (e) {
    error.value = toMessage(e);
  }
}

const confirmMessage = computed(() => {
  const j = pending.value;
  if (!j) return "";
  return `${j.loc.label} will move from ${j.loc.path} to ${j.dest}. ${STOPS[j.loc.key]} will be stopped first and the files are copied (${formatBytes(j.loc.sizeBytes)}), which can take a while. The old folder is deleted only after the copy is verified. ServerApp then restarts.`;
});
</script>

<template>
  <LoadingState v-if="!items && !loadError" label="Reading folder sizes…" />
  <ErrorState v-else-if="loadError" title="Could not read storage locations" :message="loadError" @retry="load" />
  <div v-else>
    <p class="px-5 pt-4 text-[13px] text-text-secondary">
      Move big folders to another drive. The files are copied and checked before the old ones are deleted.
    </p>

    <div v-if="restartNeeded" class="m-5 mb-0 flex items-center gap-3 rounded-card bg-accent-lime-soft p-3 text-[13px]" role="status">
      <span class="flex-1">The move is finished. Restart ServerApp so it uses the new location.</span>
      <BaseButton variant="primary" @click="restart">Restart now</BaseButton>
    </div>
    <p v-if="error" class="m-5 mb-0 rounded-control bg-danger/10 p-3 text-xs whitespace-pre-wrap text-danger" role="alert">{{ error }}</p>

    <ul class="divide-y divide-border-subtle">
      <li v-for="loc in items" :key="loc.key" class="flex flex-col gap-2 px-5 py-4 text-[13px]">
        <div class="flex items-center gap-3">
          <div class="min-w-0 flex-1">
            <p class="font-medium">{{ loc.label }} <span class="ml-1 text-xs font-normal text-text-secondary tabular-nums">{{ loc.exists ? formatBytes(loc.sizeBytes) : "empty" }}</span></p>
            <p class="text-xs text-text-secondary">{{ loc.description }}</p>
          </div>
          <BaseButton size="sm" :disabled="busy" @click="choose(loc)"><FolderInput :size="13" aria-hidden="true" /> Move…</BaseButton>
          <BaseButton v-if="!loc.isDefault" size="sm" :disabled="busy" title="Move back to the default folder" @click="reset(loc)">
            <RotateCcw :size="13" aria-hidden="true" /> Default
          </BaseButton>
        </div>
        <div class="flex min-w-0 items-center gap-1">
          <code class="truncate font-mono text-xs" :title="loc.path">{{ loc.path }}</code>
          <CopyButton :text="loc.path" label="Copy path" />
          <BaseButton size="sm" :aria-label="`Open ${loc.label} folder`" :disabled="!loc.exists" @click="services.reveal(loc.path)"><FolderOpen :size="13" aria-hidden="true" /></BaseButton>
          <span v-if="!loc.isDefault" class="ml-1 text-xs text-text-secondary">(moved)</span>
        </div>
        <div v-if="moving?.key === loc.key" class="flex flex-col gap-1.5">
          <ProgressBar :percent="percent" :label="`Moving ${loc.label}`" />
          <p class="text-xs text-text-secondary">
            {{ progress?.phase === "finishing" ? "Finishing…" : "Copying…" }}
            <template v-if="progress && progress.totalBytes > 0">{{ formatBytes(progress.copiedBytes) }} of {{ formatBytes(progress.totalBytes) }}</template>
          </p>
        </div>
      </li>
    </ul>

    <ConfirmDialog
      :open="pending !== undefined"
      :title="`Move ${pending?.loc.label ?? ''}?`"
      :message="confirmMessage"
      confirm-label="Move"
      @confirm="confirmMove"
      @cancel="pending = undefined"
    />
  </div>
</template>
