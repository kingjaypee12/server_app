<script setup lang="ts">
import { onMounted, ref } from "vue";
import { ExternalLink, FolderOpen, Pencil, Play, ScrollText, Trash2, X } from "lucide-vue-next";
import BaseButton from "../common/BaseButton.vue";
import CopyButton from "../common/CopyButton.vue";
import StatusBadge from "../common/StatusBadge.vue";
import type { ServiceSummary } from "../../types/service";
import type { SiteSummary } from "../../types/site";
import { DEFAULT_PHP } from "../../utils/php";
import { SITE_TYPE_LABELS, webRoot } from "../../utils/siteLabels";

/** Side panel with everything known about one site. Only shows facts the backend can actually vouch for. */
defineProps<{ site: SiteSummary; webServerName?: string; webServerStatus?: string; phpOptions?: ServiceSummary[]; phpBusy?: boolean }>();
const emit = defineEmits<{ close: []; open: []; reveal: [path: string]; remove: []; setPhp: [id: string]; edit: []; runDev: []; logs: [] }>();

const dialog = ref<HTMLDialogElement | null>(null);
// The parent mounts this only while a site is selected, so open as soon as it exists.
onMounted(() => dialog.value?.showModal());
</script>

<template>
  <dialog
    ref="dialog"
    class="m-0 ml-auto h-full max-h-none w-[min(26rem,100vw)] max-w-none flex-col border-l border-border-subtle bg-panel-bg p-0 text-text-primary backdrop:bg-black/50 open:flex"
    @cancel.prevent="emit('close')"
  >
    <template v-if="site">
      <header class="flex items-start gap-2 border-b border-border-subtle px-5 py-4">
        <div class="min-w-0 flex-1">
          <h2 class="truncate text-base font-semibold">{{ site.name }}</h2>
          <p class="truncate text-xs text-text-secondary">{{ site.domain }}</p>
        </div>
        <button type="button" class="grid size-7 place-items-center rounded-control text-text-secondary hover:bg-panel-hover" aria-label="Close details" @click="emit('close')">
          <X :size="15" aria-hidden="true" />
        </button>
      </header>

      <div class="min-h-0 flex-1 overflow-y-auto px-5 py-4">
        <div class="flex items-center gap-3">
          <StatusBadge :status="site.status" />
          <span v-if="site.message" class="text-xs text-text-secondary">{{ site.message }}</span>
        </div>

        <div class="mt-4 flex flex-wrap gap-2">
          <BaseButton variant="primary" size="sm" @click="emit('open')">
            <ExternalLink :size="13" aria-hidden="true" /> Open in browser
          </BaseButton>
          <CopyButton :text="`https://${site.domain}`" label="Copy URL" />
          <BaseButton v-if="site.rootPath" size="sm" @click="emit('reveal', site.rootPath)">
            <FolderOpen :size="13" aria-hidden="true" /> Open folder
          </BaseButton>
          <BaseButton v-if="site.type === 'proxy' && site.rootPath" size="sm" @click="emit('runDev')">
            <Play :size="13" aria-hidden="true" /> Run dev server
          </BaseButton>
          <BaseButton size="sm" @click="emit('logs')">
            <ScrollText :size="13" aria-hidden="true" /> Logs
          </BaseButton>
          <BaseButton size="sm" @click="emit('edit')">
            <Pencil :size="13" aria-hidden="true" /> Edit
          </BaseButton>
        </div>

        <dl class="mt-5 grid grid-cols-[7rem_1fr] gap-y-3 text-[13px]">
          <dt class="text-text-secondary">Type</dt>
          <dd>{{ SITE_TYPE_LABELS[site.type] }}</dd>
          <template v-if="site.rootPath">
            <dt class="text-text-secondary">Project folder</dt>
            <dd class="font-mono text-xs break-all">{{ site.rootPath }}</dd>
            <dt class="text-text-secondary">Web root</dt>
            <dd class="font-mono text-xs break-all">{{ webRoot(site.type, site.rootPath) }}</dd>
          </template>
          <template v-if="site.port">
            <dt class="text-text-secondary">Dev server</dt>
            <dd>127.0.0.1:{{ site.port }}</dd>
          </template>
          <template v-if="site.type === 'laravel' || site.type === 'php' || site.type === 'static'">
            <dt class="text-text-secondary"><label for="site-php">PHP</label></dt>
            <dd>
              <select
                v-if="phpOptions?.length"
                id="site-php"
                class="h-8 rounded-control border border-border-strong bg-app-bg px-2 text-[13px]"
                :value="site.phpId ?? (site.type === 'static' ? '' : DEFAULT_PHP)"
                :disabled="phpBusy"
                @change="emit('setPhp', ($event.target as HTMLSelectElement).value)"
              >
                <option v-if="site.type === 'static'" value="">None (plain files only)</option>
                <option v-for="p in phpOptions" :key="p.id" :value="p.id">{{ p.name.replace(" (FastCGI)", "") }} ({{ p.activeVersion }})</option>
              </select>
              <span v-else>{{ site.phpVersion ?? (site.type === "static" ? "None" : "Not installed") }}</span>
            </dd>
          </template>
          <dt class="text-text-secondary">HTTPS</dt>
          <dd>Signed by a local certificate authority on this computer</dd>
          <dt class="text-text-secondary">Web server</dt>
          <dd>{{ webServerName ?? "Web server" }} is {{ webServerStatus ?? "unknown" }}</dd>
        </dl>
      </div>

      <footer class="border-t border-border-subtle px-5 py-3">
        <BaseButton variant="danger" size="sm" @click="emit('remove')">
          <Trash2 :size="13" aria-hidden="true" /> Remove from ServerApp
        </BaseButton>
        <p class="mt-2 text-xs text-text-secondary">Your project files are not deleted.</p>
      </footer>
    </template>
  </dialog>
</template>
