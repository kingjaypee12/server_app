<script setup lang="ts">
import { computed, ref } from "vue";
import { Play, Plus, Square } from "lucide-vue-next";
import BaseButton from "../components/common/BaseButton.vue";
import ConfirmDialog from "../components/common/ConfirmDialog.vue";
import ErrorState from "../components/common/ErrorState.vue";
import LoadingState from "../components/common/LoadingState.vue";
import PageContainer from "../components/layout/PageContainer.vue";
import PhpRuntimePanel from "../components/services/PhpRuntimePanel.vue";
import ServiceCard from "../components/services/ServiceCard.vue";
import ServiceLogsDialog from "../components/services/ServiceLogsDialog.vue";
import { useSettingsStore } from "../stores/settings";
import { useServicesStore } from "../stores/services";
import { useSitesStore } from "../stores/sites";
import { DEFAULT_PHP, isPhpId } from "../utils/php";

const store = useServicesStore();
const sitesStore = useSitesStore();

const logsId = ref<string | undefined>();
const uninstallId = ref<string | undefined>();
const confirmStop = ref(false);
const settings = useSettingsStore();

function requestStopAll() {
  if (settings.confirmStopAll) confirmStop.value = true;
  else void stopAll();
}

const logsService = computed(() => (logsId.value ? store.byId(logsId.value) : undefined));
const uninstallTarget = computed(() => (uninstallId.value ? store.byId(uninstallId.value) : undefined));
// PHP versions get their own panel; the cards are for the other services. Services that are not
// installed stay out of the grid: "Add Service" in the header lists them for installing.
const cardServices = computed(() => store.services.filter((s) => !isPhpId(s.id) && s.status !== "not_installed"));
const availableServices = computed(() => store.services.filter((s) => !isPhpId(s.id) && s.status === "not_installed"));
const addMenu = ref<HTMLDetailsElement | null>(null);
function addService(id: string) {
  if (addMenu.value) addMenu.value.open = false;
  store.requestInstall(id);
}

/** Laravel sites that would lose their PHP if this version were uninstalled. */
const uninstallMessage = computed(() => {
  const base = "Removes the program files. Your data, configuration and logs are kept, so reinstalling picks up where you left off.";
  const id = uninstallId.value;
  if (!id || !isPhpId(id)) return base;
  const users = sitesStore.sites.filter((s) => s.type === "laravel" && (s.phpId ?? DEFAULT_PHP) === id);
  return users.length
    ? `${users.length} Laravel site${users.length === 1 ? " uses" : "s use"} this version (${users.map((s) => s.domain).join(", ")}) and will stop loading. ${base}`
    : base;
});

const canStartAll = computed(() => store.services.some((s) => s.status === "stopped" || s.status === "error"));
const canStopAll = computed(() => store.runningCount > 0);
const locked = computed(() => store.bulk !== undefined);

async function confirmUninstall() {
  const id = uninstallId.value;
  uninstallId.value = undefined;
  if (id) await store.uninstall(id);
}
async function stopAll() {
  confirmStop.value = false;
  await store.stopAll();
}
</script>

<template>
  <Teleport to="#header-actions">
    <details v-if="availableServices.length" ref="addMenu" class="relative">
      <summary
        class="inline-flex h-8 cursor-pointer list-none items-center gap-1.5 rounded-control border border-border-strong px-3 text-[13px] font-medium hover:bg-panel-hover"
      >
        <Plus :size="13" aria-hidden="true" /> Add Service
      </summary>
      <ul class="absolute right-0 z-20 mt-1 w-64 rounded-card border border-border-strong bg-panel-bg py-1 shadow-xl">
        <li v-for="s in availableServices" :key="s.id">
          <button
            type="button"
            class="flex w-full flex-col px-3 py-1.5 text-left hover:bg-panel-hover disabled:opacity-40"
            :disabled="locked || store.busy"
            @click="addService(s.id)"
          >
            <span class="text-[13px] text-text-primary">{{ s.name }}</span>
            <span class="text-xs text-text-secondary">{{ s.description }}</span>
          </button>
        </li>
      </ul>
    </details>
    <BaseButton :disabled="!canStopAll || store.busy" :loading="store.bulk === 'stop'" @click="requestStopAll">
      <Square :size="13" aria-hidden="true" /> Stop All
    </BaseButton>
    <BaseButton variant="primary" :disabled="!canStartAll || store.busy" :loading="store.bulk === 'start'" @click="store.startAll()">
      <Play :size="13" aria-hidden="true" /> Start All
    </BaseButton>
  </Teleport>

  <PageContainer>
    <LoadingState v-if="store.loading" label="Reading your services…" />
    <ErrorState
      v-else-if="store.loadError && store.services.length === 0"
      title="Could not read your services"
      :message="store.loadError"
      @retry="store.load()"
    />
    <div v-else class="flex flex-col gap-6">
      <div class="grid grid-cols-2 gap-4 max-lg:grid-cols-1 min-[1400px]:grid-cols-3">
        <ServiceCard
          v-for="s in cardServices"
          :key="s.id"
          :service="s"
          :disabled="locked"
          @start="store.start(s.id)"
          @stop="store.stop(s.id)"
          @restart="store.restart(s.id)"
          @install="store.requestInstall(s.id)"
          @logs="logsId = s.id"
          @uninstall="uninstallId = s.id"
          @reveal="store.reveal($event)"
        />
      </div>
      <PhpRuntimePanel
        :versions="store.phpServices"
        :disabled="locked"
        @start="store.start($event)"
        @stop="store.stop($event)"
        @restart="store.restart($event)"
        @install="store.requestInstall($event)"
        @uninstall="uninstallId = $event"
        @logs="logsId = $event"
        @reveal="store.reveal($event)"
      />
    </div>
  </PageContainer>

  <ServiceLogsDialog :service="logsService" @close="logsId = undefined" />

  <ConfirmDialog
    :open="uninstallTarget !== undefined"
    :title="`Uninstall ${uninstallTarget?.name ?? ''}?`"
    :message="uninstallMessage"
    confirm-label="Uninstall"
    danger
    @confirm="confirmUninstall"
    @cancel="uninstallId = undefined"
  />
  <ConfirmDialog
    :open="confirmStop"
    title="Stop all services?"
    message="Running sites and databases will go offline. Database data is kept."
    confirm-label="Stop all"
    danger
    @confirm="stopAll"
    @cancel="confirmStop = false"
  />
</template>
