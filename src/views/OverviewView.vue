<script setup lang="ts">
import { computed, ref } from "vue";
import { useRouter } from "vue-router";
import { FileCode, Globe, Play, Server, Square } from "lucide-vue-next";
import BaseButton from "../components/common/BaseButton.vue";
import ConfirmDialog from "../components/common/ConfirmDialog.vue";
import ErrorState from "../components/common/ErrorState.vue";
import LoadingState from "../components/common/LoadingState.vue";
import PageContainer from "../components/layout/PageContainer.vue";
import ActivityList from "../components/overview/ActivityList.vue";
import AttentionPanel from "../components/overview/AttentionPanel.vue";
import RecentSites from "../components/overview/RecentSites.vue";
import ServiceRow from "../components/overview/ServiceRow.vue";
import SummaryCard from "../components/overview/SummaryCard.vue";
import { useIssues } from "../composables/useIssues";
import { useActivityStore } from "../stores/activity";
import { useSettingsStore } from "../stores/settings";
import { useServicesStore } from "../stores/services";
import { useSitesStore } from "../stores/sites";

const router = useRouter();
const servicesStore = useServicesStore();
const sitesStore = useSitesStore();
const activityStore = useActivityStore();
const { issues } = useIssues();

const confirmStop = ref(false);
const settings = useSettingsStore();

function requestStopAll() {
  if (settings.confirmStopAll) confirmStop.value = true;
  else void stopAll();
}

const canStartAll = computed(() => servicesStore.services.some((s) => s.status === "stopped" || s.status === "error"));
const canStopAll = computed(() => servicesStore.runningCount > 0);

// PHP can have several versions later; today there is at most one.
const phpCount = computed(() => servicesStore.installedPhp.length);
const phpHint = computed(() =>
  phpCount.value ? servicesStore.installedPhp.map((p) => p.activeVersion).join(", ") : "PHP is not installed",
);
const notInstalledCount = computed(() => servicesStore.services.length - servicesStore.installed.length);

async function stopAll() {
  confirmStop.value = false;
  await servicesStore.stopAll();
}
</script>

<template>
  <!-- Page actions render in the shared header. -->
  <Teleport to="#header-actions">
    <BaseButton
      :disabled="!canStopAll || servicesStore.busy"
      :loading="servicesStore.bulk === 'stop'"
      @click="requestStopAll"
    >
      <Square :size="13" aria-hidden="true" /> Stop All
    </BaseButton>
    <BaseButton
      variant="primary"
      :disabled="!canStartAll || servicesStore.busy"
      :loading="servicesStore.bulk === 'start'"
      @click="servicesStore.startAll()"
    >
      <Play :size="13" aria-hidden="true" /> Start All
    </BaseButton>
  </Teleport>

  <PageContainer>
    <LoadingState v-if="servicesStore.loading" label="Reading your environment…" />
    <ErrorState
      v-else-if="servicesStore.loadError && servicesStore.services.length === 0"
      title="Could not read your environment"
      :message="servicesStore.loadError"
      @retry="servicesStore.load()"
    />

    <div v-else class="flex flex-col gap-5">
      <AttentionPanel v-if="issues.length > 0" :issues="issues" />

      <!-- Memory usage is intentionally absent: the backend does not measure it yet. -->
      <div class="grid grid-cols-3 gap-4 max-md:grid-cols-1">
        <SummaryCard
          label="Services running"
          :icon="Server"
          :value="`${servicesStore.runningCount} / ${servicesStore.installed.length}`"
          :hint="notInstalledCount > 0 ? `${notInstalledCount} not installed` : 'All installed services listed'"
        />
        <SummaryCard
          label="Active sites"
          :icon="Globe"
          :value="String(sitesStore.onlineCount)"
          :hint="`${sitesStore.sites.length} configured`"
        />
        <SummaryCard
          label="Installed PHP versions"
          :icon="FileCode"
          :value="phpCount === 1 ? '1 version' : `${phpCount} versions`"
          :hint="phpHint"
        />
      </div>

      <div class="grid grid-cols-5 gap-5 max-lg:grid-cols-1">
        <section class="col-span-3 max-lg:col-span-1">
          <div class="mb-2 flex items-center justify-between">
            <h2 class="text-[15px] font-semibold">Services</h2>
            <button class="text-xs text-accent-lime hover:underline" @click="router.push('/services')">
              Manage all
            </button>
          </div>
          <ul class="divide-y divide-border-subtle rounded-card border border-border-subtle bg-panel-bg">
            <ServiceRow
              v-for="s in servicesStore.overviewServices"
              :key="s.id"
              :service="s"
              :disabled="servicesStore.bulk !== undefined"
              @start="servicesStore.start(s.id)"
              @stop="servicesStore.stop(s.id)"
              @install="servicesStore.requestInstall(s.id)"
            />
          </ul>
        </section>

        <div class="col-span-2 flex flex-col gap-5 max-lg:col-span-1">
          <section>
            <div class="mb-2 flex items-center justify-between">
              <h2 class="text-[15px] font-semibold">Recent sites</h2>
              <button class="text-xs text-accent-lime hover:underline" @click="router.push('/sites')">
                View all
              </button>
            </div>
            <div class="rounded-card border border-border-subtle bg-panel-bg">
              <RecentSites :sites="sitesStore.recent.slice(0, 5)" @open="sitesStore.open($event)" />
            </div>
          </section>

          <section>
            <h2 class="mb-2 text-[15px] font-semibold">Recent activity</h2>
            <div class="rounded-card border border-border-subtle bg-panel-bg">
              <ActivityList :events="activityStore.events" />
            </div>
          </section>
        </div>
      </div>
    </div>
  </PageContainer>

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
