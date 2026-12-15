<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from "vue";
import { FolderOpen } from "lucide-vue-next";
import BaseButton from "../common/BaseButton.vue";
import { repositories } from "../../services/repositories";
import type { NewSite } from "../../services/repositories/types";
import { toMessage } from "../../services/tauri/commands";
import { useServicesStore } from "../../stores/services";
import { useSitesStore } from "../../stores/sites";
import type { SiteSummary } from "../../types/site";
import { DEFAULT_PHP } from "../../utils/php";
import { SITE_TYPE_LABELS, domainError } from "../../utils/siteLabels";

const props = defineProps<{ site: SiteSummary }>();
const emit = defineEmits<{ close: [] }>();

const sites = useSitesStore();
const services = useServicesStore();

const TYPES = ["laravel", "php", "static", "spa", "proxy"] as const;
const DEFAULT_DEV_COMMAND = "npm run dev";

const form = reactive({
  domain: props.site.domain,
  type: (props.site.type === "unknown" ? "static" : props.site.type) as NewSite["type"],
  folder: props.site.rootPath,
  port: String(props.site.port ?? 5173),
  devCommand: props.site.devCommand ?? "",
  // Laravel always has a version (default if unset); a static site only has one when it opted in ("" = none).
  php: props.site.phpId ?? (props.site.type === "laravel" || props.site.type === "php" ? DEFAULT_PHP : ""),
});

watch(
  () => form.type,
  (type) => {
    if ((type === "laravel" || type === "php") && !form.php) form.php = DEFAULT_PHP;
    else if (type === "static" && props.site.type !== "static") form.php = "";
  },
);

// Port, dev command and PHP only make sense for one type each, so only that type shows them.
const isDevServer = computed(() => form.type === "proxy");
// Laravel and PHP/WordPress sites always run PHP, so they always have a version.
const isLaravel = computed(() => form.type === "laravel" || form.type === "php");
const isStatic = computed(() => form.type === "static");

const portNumber = computed(() => Number(form.port));
const portError = computed(() =>
  isDevServer.value && !(Number.isInteger(portNumber.value) && portNumber.value >= 1 && portNumber.value <= 65535)
    ? "Enter a port between 1 and 65535"
    : undefined,
);
const domainProblem = computed(() => {
  const d = domainError(form.domain);
  if (d) return d;
  if (form.domain !== props.site.domain && sites.sites.some((s) => s.domain === form.domain)) return `${form.domain} is already used by another site`;
  return undefined;
});
const folderProblem = computed(() => (!isDevServer.value && !form.folder.trim() ? "Choose the project folder" : undefined));
const commandProblem = computed(() =>
  isDevServer.value && (form.devCommand.length > 300 || /[\r\n]/.test(form.devCommand)) ? "Use a single line of at most 300 characters" : undefined,
);
const valid = computed(() => !domainProblem.value && !folderProblem.value && !portError.value && !commandProblem.value);
const domainChanged = computed(() => form.domain !== props.site.domain);

const saving = ref(false);
const error = ref<string | undefined>();

async function browse() {
  try {
    const picked = await repositories.sites.pickFolder();
    if (picked) form.folder = picked;
  } catch (e) {
    error.value = toMessage(e);
  }
}

async function save() {
  if (!valid.value || saving.value) return;
  saving.value = true;
  error.value = undefined;
  const payload: NewSite = {
    domain: form.domain.trim(),
    type: form.type,
    rootPath: form.folder.trim(),
    port: isDevServer.value ? portNumber.value : undefined,
    php: isLaravel.value ? form.php : isStatic.value && form.php ? form.php : undefined,
    devCommand: isDevServer.value && form.devCommand.trim() ? form.devCommand.trim() : undefined,
  };
  error.value = await sites.update(props.site.domain, payload);
  saving.value = false;
  if (!error.value) emit("close");
}

const dialog = ref<HTMLDialogElement | null>(null);
onMounted(() => dialog.value?.showModal());
</script>

<template>
  <dialog
    ref="dialog"
    class="m-auto w-[min(32rem,calc(100vw-2rem))] rounded-card border border-border-subtle bg-panel-bg p-0 text-text-primary backdrop:bg-black/50"
    @cancel.prevent="!saving && emit('close')"
  >
    <form class="flex flex-col" @submit.prevent="save">
      <header class="border-b border-border-subtle px-5 py-4">
        <h2 class="text-base font-semibold">Edit {{ site.domain }}</h2>
      </header>

      <div class="flex flex-col gap-4 px-5 py-4">
        <label class="flex flex-col gap-1.5 text-[13px]">
          <span class="font-medium">Local domain</span>
          <input v-model="form.domain" type="text" class="field" autocomplete="off" spellcheck="false" />
          <span v-if="domainProblem" class="text-xs text-danger">{{ domainProblem }}</span>
          <span v-else-if="domainChanged" class="text-xs text-text-secondary">Changing the domain updates the hosts file, so Windows will ask for administrator permission.</span>
          <span v-else class="text-xs text-text-secondary">Must end in .test</span>
        </label>

        <label class="flex flex-col gap-1.5 text-[13px]">
          <span class="font-medium">Type</span>
          <select v-model="form.type" class="field w-48">
            <option v-for="t in TYPES" :key="t" :value="t">{{ SITE_TYPE_LABELS[t] }}</option>
          </select>
        </label>

        <div class="flex flex-col gap-1.5 text-[13px]">
          <label for="edit-folder" class="font-medium">Project folder<template v-if="isDevServer"> (optional)</template></label>
          <div class="flex gap-2">
            <input id="edit-folder" v-model="form.folder" type="text" class="field flex-1 font-mono text-xs" spellcheck="false" />
            <BaseButton @click="browse"><FolderOpen :size="14" aria-hidden="true" /> Browse</BaseButton>
          </div>
          <span v-if="folderProblem" class="text-xs text-danger">{{ folderProblem }}</span>
        </div>

        <template v-if="isDevServer">
          <label class="flex flex-col gap-1.5 text-[13px]">
            <span class="font-medium">Dev server port</span>
            <input v-model="form.port" type="text" inputmode="numeric" class="field w-32" />
            <span v-if="portError" class="text-xs text-danger">{{ portError }}</span>
            <span v-else class="text-xs text-text-secondary">Vite uses 5173 by default.</span>
          </label>
          <label class="flex flex-col gap-1.5 text-[13px]">
            <span class="font-medium">Run command</span>
            <input v-model="form.devCommand" type="text" class="field font-mono text-xs" :placeholder="DEFAULT_DEV_COMMAND" spellcheck="false" />
            <span v-if="commandProblem" class="text-xs text-danger">{{ commandProblem }}</span>
            <span v-else class="text-xs text-text-secondary">Typed into a terminal in the project folder when you press Run. Leave empty for <code class="font-mono">{{ DEFAULT_DEV_COMMAND }}</code>. The port above is passed as <code class="font-mono">PORT</code> (Nuxt, Next, Bun). For Vite use <code class="font-mono">npm run dev -- --port {port}</code>.</span>
          </label>
        </template>

        <label v-if="(isLaravel || isStatic) && services.installedPhp.length" class="flex flex-col gap-1.5 text-[13px]">
          <span class="font-medium">PHP version</span>
          <select v-model="form.php" class="field w-56">
            <option v-if="isStatic" value="">None (plain files only)</option>
            <option v-for="p in services.installedPhp" :key="p.id" :value="p.id">{{ p.name.replace(" (FastCGI)", "") }} ({{ p.activeVersion }})</option>
          </select>
        </label>

        <p v-if="error" class="rounded-control bg-danger/10 p-3 text-xs whitespace-pre-wrap text-danger" role="alert">{{ error }}</p>
      </div>

      <footer class="flex justify-end gap-2 border-t border-border-subtle px-5 py-3">
        <BaseButton :disabled="saving" @click="emit('close')">Cancel</BaseButton>
        <BaseButton type="submit" variant="primary" :loading="saving" :disabled="!valid">Save changes</BaseButton>
      </footer>
    </form>
  </dialog>
</template>

<style scoped>
.field {
  height: 2rem;
  padding: 0 0.625rem;
  border-radius: var(--radius-control);
  border: 1px solid var(--color-border-strong);
  background: var(--color-app-bg);
  color: var(--color-text-primary);
  font-size: 13px;
}
.field::placeholder {
  color: var(--color-text-muted);
}
</style>
