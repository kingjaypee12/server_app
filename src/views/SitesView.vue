<script setup lang="ts">
import { computed, ref } from "vue";
import { ExternalLink, FolderOpen, Globe, Pencil, Play, Plus, ScrollText, Search, Sparkles, SquareTerminal } from "lucide-vue-next";
import BaseButton from "../components/common/BaseButton.vue";
import ConfirmDialog from "../components/common/ConfirmDialog.vue";
import EmptyState from "../components/common/EmptyState.vue";
import ErrorState from "../components/common/ErrorState.vue";
import LoadingState from "../components/common/LoadingState.vue";
import StatusBadge from "../components/common/StatusBadge.vue";
import PageContainer from "../components/layout/PageContainer.vue";
import NewSiteWizard from "../components/sites/NewSiteWizard.vue";
import SiteDetailDialog from "../components/sites/SiteDetailDialog.vue";
import SiteEditDialog from "../components/sites/SiteEditDialog.vue";
import SiteLogsDialog from "../components/sites/SiteLogsDialog.vue";
import { useRouter } from "vue-router";
import { useDiagnoseStore } from "../stores/diagnose";
import { useServicesStore } from "../stores/services";
import { useTerminalsStore } from "../stores/terminals";
import { useSitesStore } from "../stores/sites";
import type { SiteStatus, SiteSummary, SiteType } from "../types/site";
import { devCommandLine } from "../utils/devServer";
import { SITE_TYPE_LABELS } from "../utils/siteLabels";

const TYPE_OPTIONS = ["laravel", "php", "static", "spa", "proxy"] as const;
const store = useSitesStore();
const services = useServicesStore();

const query = ref("");
const typeFilter = ref<SiteType | "all">("all");
const diagnose = useDiagnoseStore();
const statusFilter = ref<SiteStatus | "all">("all");
const sort = ref<"name" | "recent">("name");

const wizardOpen = ref(false);
const selectedId = ref<string | undefined>();
const confirmRemove = ref(false);

const selected = computed(() => store.sites.find((s) => s.id === selectedId.value));

const filtered = computed(() => {
  const q = query.value.trim().toLowerCase();
  const list = store.sites.filter(
    (s) =>
      (typeFilter.value === "all" || s.type === typeFilter.value) &&
      (statusFilter.value === "all" || s.status === statusFilter.value) &&
      (!q || `${s.name} ${s.domain} ${s.rootPath}`.toLowerCase().includes(q)),
  );
  return [...list].sort((a, b) =>
    sort.value === "name"
      ? a.name.localeCompare(b.name)
      : (b.lastOpenedAt ?? "").localeCompare(a.lastOpenedAt ?? "") || a.name.localeCompare(b.name),
  );
});

const router = useRouter();
const terminals = useTerminalsStore();
function openTerminalFor(domain: string) {
  void terminals.openTab(domain);
  void router.push("/terminal");
}

/** Dev-server sites with a project folder can start their dev server in a terminal tab. */
const canRunDev = (s: SiteSummary) => s.type === "proxy" && !!s.rootPath;
function runDev(s: SiteSummary) {
  void terminals.openTab(s.domain, devCommandLine(s));
  void router.push("/terminal");
}

const logsSite = ref<SiteSummary | undefined>();
const editing = ref<SiteSummary | undefined>();
function startEdit(s: SiteSummary) {
  selectedId.value = undefined;
  editing.value = s;
}

const phpBusy = ref(false);
async function changePhp(id: string) {
  const site = selected.value;
  if (!site || phpBusy.value) return;
  phpBusy.value = true;
  try {
    await store.setPhp(site, id);
  } finally {
    phpBusy.value = false;
  }
}

async function remove() {
  const site = selected.value;
  confirmRemove.value = false;
  if (!site) return;
  if (await store.remove(site)) selectedId.value = undefined;
}

const selectClass =
  "h-8 rounded-control border border-border-strong bg-app-bg px-2 text-[13px] text-text-primary";
</script>

<template>
  <Teleport to="#header-actions">
    <BaseButton variant="primary" @click="wizardOpen = true"><Plus :size="14" aria-hidden="true" /> Add Site</BaseButton>
  </Teleport>

  <PageContainer>
    <LoadingState v-if="store.loading" label="Reading your sites…" />
    <ErrorState
      v-else-if="store.loadError && store.sites.length === 0"
      title="Could not read your sites"
      :message="store.loadError"
      @retry="store.load()"
    />
    <div v-else class="flex flex-col gap-4">
      <div v-if="store.sites.length > 0" class="flex flex-wrap items-center gap-2">
        <div class="relative min-w-52 flex-1">
          <Search :size="14" class="pointer-events-none absolute top-2.5 left-2.5 text-text-muted" aria-hidden="true" />
          <input v-model="query" type="search" placeholder="Search name, domain or path" aria-label="Search sites" :class="[selectClass, 'w-full pl-8']" />
        </div>
        <select v-model="typeFilter" aria-label="Filter by type" :class="selectClass">
          <option value="all">All types</option>
          <option v-for="id in TYPE_OPTIONS" :key="id" :value="id">{{ SITE_TYPE_LABELS[id] }}</option>
        </select>
        <select v-model="statusFilter" aria-label="Filter by status" :class="selectClass">
          <option value="all">All statuses</option>
          <option value="online">Online</option>
          <option value="stopped">Stopped</option>
          <option value="needs_attention">Needs attention</option>
          <option value="error">Error</option>
        </select>
        <select v-model="sort" aria-label="Sort" :class="selectClass">
          <option value="name">Sort: name</option>
          <option value="recent">Sort: recently opened</option>
        </select>
      </div>

      <div class="rounded-card border border-border-subtle bg-panel-bg">
        <EmptyState
          v-if="store.sites.length === 0"
          :icon="Globe"
          title="No sites yet"
          description="Add a Laravel, Vue or static project and it gets a .test address with HTTPS."
        >
          <BaseButton variant="primary" @click="wizardOpen = true"><Plus :size="14" aria-hidden="true" /> Add Site</BaseButton>
        </EmptyState>
        <EmptyState v-else-if="filtered.length === 0" compact :icon="Search" title="No sites match" description="Try a different search or clear the filters." />
        <table v-else class="w-full text-left text-[13px]">
          <thead class="border-b border-border-subtle text-xs text-text-secondary">
            <tr>
              <th class="px-4 py-2.5 font-medium">Site</th>
              <th class="px-4 py-2.5 font-medium max-md:hidden">Type</th>
              <th class="px-4 py-2.5 font-medium">Domain</th>
              <th class="px-4 py-2.5 font-medium max-lg:hidden">Runtime</th>
              <th class="px-4 py-2.5 font-medium">Status</th>
              <th class="px-4 py-2.5"><span class="sr-only">Actions</span></th>
            </tr>
          </thead>
          <tbody class="divide-y divide-border-subtle">
            <tr
              v-for="s in filtered"
              :key="s.id"
              class="cursor-pointer hover:bg-panel-hover"
              tabindex="0"
              @click="selectedId = s.id"
              @keydown.enter="selectedId = s.id"
            >
              <td class="px-4 py-3 font-medium">{{ s.name }}</td>
              <td class="px-4 py-3 text-text-secondary max-md:hidden">{{ SITE_TYPE_LABELS[s.type] }}</td>
              <td class="px-4 py-3 text-accent-lime">{{ s.domain }}</td>
              <td class="px-4 py-3 text-text-secondary max-lg:hidden">
                {{ s.phpVersion ? `PHP ${s.phpVersion}` : s.type === "proxy" ? `Port ${s.port}` : "Caddy files" }}
              </td>
              <td class="px-4 py-3"><StatusBadge :status="s.status" /></td>
              <td class="px-4 py-2" @click.stop @keydown.enter.stop>
                <div class="flex justify-end gap-1">
                  <BaseButton v-if="canRunDev(s)" variant="ghost" size="sm" :aria-label="`Run dev server for ${s.name}`" title="Run dev server" @click="runDev(s)">
                    <Play :size="14" aria-hidden="true" />
                  </BaseButton>
                  <BaseButton variant="ghost" size="sm" :aria-label="`Open ${s.domain} in browser`" title="Open in browser" @click="store.open(s)">
                    <ExternalLink :size="14" aria-hidden="true" />
                  </BaseButton>
                  <BaseButton variant="ghost" size="sm" :disabled="!s.rootPath" :aria-label="`Open ${s.name} folder in Explorer`" title="Open folder in Explorer" @click="services.reveal(s.rootPath)">
                    <FolderOpen :size="14" aria-hidden="true" />
                  </BaseButton>
                  <BaseButton variant="ghost" size="sm" :disabled="!s.rootPath" :aria-label="`Open terminal in ${s.name}`" title="Open terminal here" @click="openTerminalFor(s.domain)">
                    <SquareTerminal :size="14" aria-hidden="true" />
                  </BaseButton>
                  <BaseButton variant="ghost" size="sm" :aria-label="`Ask AI about ${s.name}`" title="Ask AI to check this site" @click="diagnose.openWith(`Check the site ${s.domain}. Is it working? If not, find out why.`)">
                    <Sparkles :size="14" aria-hidden="true" />
                  </BaseButton>
                  <BaseButton variant="ghost" size="sm" :aria-label="`View logs for ${s.name}`" title="View logs" @click="logsSite = s">
                    <ScrollText :size="14" aria-hidden="true" />
                  </BaseButton>
                  <BaseButton variant="ghost" size="sm" :aria-label="`Edit ${s.name}`" title="Edit site" @click="startEdit(s)">
                    <Pencil :size="14" aria-hidden="true" />
                  </BaseButton>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </div>
  </PageContainer>

  <SiteDetailDialog
    v-if="selected"
    :site="selected"
    :web-server-name="services.webServer?.name"
    :web-server-status="services.webServer?.status.replace('_', ' ')"
    @close="selectedId = undefined"
    @open="selected && store.open(selected)"
    @reveal="services.reveal($event)"
    :php-options="services.installedPhp"
    :php-busy="phpBusy"
    @set-php="changePhp"
    @remove="confirmRemove = true"
    @edit="selected && startEdit(selected)"
    @logs="logsSite = selected"
    @run-dev="selected && runDev(selected)"
  />
  <SiteLogsDialog v-if="logsSite" :key="logsSite.id" :site="logsSite" @close="logsSite = undefined" />
  <SiteEditDialog v-if="editing" :key="editing.id" :site="editing" @close="editing = undefined" />
  <ConfirmDialog
    :open="confirmRemove"
    :title="`Remove ${selected?.domain ?? 'site'}?`"
    message="This removes the site from ServerApp, its hosts entry and its Caddy route. Your project files are not deleted. Windows will ask for administrator permission."
    confirm-label="Remove site"
    danger
    @confirm="remove"
    @cancel="confirmRemove = false"
  />
  <NewSiteWizard :open="wizardOpen" @close="wizardOpen = false" />
</template>
