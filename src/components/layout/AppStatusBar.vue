<script setup lang="ts">
import { computed } from "vue";
import { ArrowUpCircle, LoaderCircle } from "lucide-vue-next";
import { useIssues } from "../../composables/useIssues";
import { usingMockData } from "../../services/repositories";
import { useServicesStore } from "../../stores/services";
import { useSitesStore } from "../../stores/sites";
import { useUpdaterStore } from "../../stores/updater";

// Everything here is derived from the shared stores: never hard-coded.
const servicesStore = useServicesStore();
const sitesStore = useSitesStore();
const updater = useUpdaterStore();
const { issues } = useIssues();

const environment = computed(() => {
  if (servicesStore.loading) return { label: "Checking…", tone: "text-text-secondary" };
  if (issues.value.length > 0) return { label: "Needs attention", tone: "text-warning" };
  const installed = servicesStore.installed.length;
  if (installed === 0) return { label: "Nothing installed yet", tone: "text-text-secondary" };
  if (servicesStore.runningCount === installed) return { label: "Environment ready", tone: "text-success" };
  if (servicesStore.runningCount > 0) return { label: "Partially running", tone: "text-text-secondary" };
  return { label: "Stopped", tone: "text-text-secondary" };
});

const operation = computed(() => {
  const ops = Object.entries(servicesStore.ops);
  if (ops.length === 0) return undefined;
  const [id, op] = ops[0];
  const name = servicesStore.byId(id)?.name ?? id;
  return `${op === "starting" ? "Starting" : "Stopping"} ${name}…`;
});
</script>

<template>
  <footer
    class="flex h-7 shrink-0 items-center gap-5 border-t border-border-subtle bg-sidebar-bg px-4 text-xs text-text-secondary"
  >
    <span class="flex items-center gap-1.5">
      <span
        class="inline-block size-2 rounded-full"
        :class="servicesStore.runningCount > 0 ? 'bg-success' : 'bg-text-muted'"
        aria-hidden="true"
      />
      {{ servicesStore.runningCount }} service{{ servicesStore.runningCount === 1 ? "" : "s" }} running
    </span>
    <span>
      {{ sitesStore.sites.length }} site{{ sitesStore.sites.length === 1 ? "" : "s" }} configured
    </span>
    <span :class="environment.tone">{{ environment.label }}</span>

    <span v-if="operation" class="flex items-center gap-1.5 text-info">
      <LoaderCircle :size="12" class="animate-spin" aria-hidden="true" />
      {{ operation }}
    </span>

    <RouterLink
      v-if="updater.available"
      :to="{ path: '/settings', query: { section: 'updates' } }"
      class="ml-auto flex items-center gap-1.5 rounded bg-accent-lime-soft px-2 py-0.5 font-medium text-accent-lime hover:underline"
      title="Open Settings to install the update"
    >
      <ArrowUpCircle :size="12" aria-hidden="true" />
      {{ updater.state === "available" ? `Update ${updater.version} available` : "Updating…" }}
    </RouterLink>

    <span
      v-if="usingMockData"
      class="ml-auto rounded bg-warning/15 px-2 py-0.5 font-medium text-warning"
      title="No backend connected: you are looking at sample data"
    >
      Mock data
    </span>
  </footer>
</template>
