<script setup lang="ts">
import { computed } from "vue";
import { Check, Play, Square } from "lucide-vue-next";
import BaseButton from "../components/common/BaseButton.vue";
import StatusBadge from "../components/common/StatusBadge.vue";
import PageContainer from "../components/layout/PageContainer.vue";
import { useServicesStore } from "../stores/services";
import { WEB_SERVERS, useSettingsStore, type WebServerId } from "../stores/settings";

const services = useServicesStore();
const settings = useSettingsStore();

const BLURBS: Record<WebServerId, string> = {
  caddy: "The default. Automatic local HTTPS and the simplest setup. Recommended for most projects.",
  nginx: "Fast and widely used on production servers. Pick it to mirror an Nginx deployment.",
  apache: "The classic. Pick it if your project relies on Apache behaviour such as .htaccess files.",
};

const cards = computed(() =>
  WEB_SERVERS.map((w) => ({ ...w, service: services.byId(w.id), chosen: settings.webServer === w.id, blurb: BLURBS[w.id] })),
);
const locked = computed(() => services.busy);
</script>

<template>
  <PageContainer>
    <p class="mb-4 max-w-2xl text-[13px] text-text-secondary">
      Choose the web server that serves your <code class="font-mono">.test</code> sites. Only one can run at a time because they share
      ports 80 and 443. Switching stops the running one and starts the new one in its place.
    </p>

    <div class="grid grid-cols-3 gap-4 max-xl:grid-cols-1" role="radiogroup" aria-label="Web server">
      <section
        v-for="c in cards"
        :key="c.id"
        class="flex flex-col rounded-card border p-4"
        :class="c.chosen ? 'border-accent-lime bg-accent-lime-soft/30' : 'border-border-subtle bg-panel-bg'"
      >
        <header class="flex items-start justify-between gap-2">
          <div>
            <h2 class="flex items-center gap-1.5 text-[15px] font-semibold">
              {{ c.label }}
              <span v-if="c.chosen" class="inline-flex items-center gap-1 rounded-control bg-accent-lime-soft px-1.5 py-0.5 text-[11px] font-medium text-accent-lime">
                <Check :size="11" aria-hidden="true" /> In use
              </span>
            </h2>
            <p class="text-xs text-text-secondary">
              {{ c.service?.activeVersion ? `Version ${c.service.activeVersion}` : c.service?.availableVersion ? `Version ${c.service.availableVersion} available` : "" }}
            </p>
          </div>
          <StatusBadge v-if="c.service" :status="c.service.status" />
        </header>

        <p class="mt-3 flex-1 text-[13px] text-text-secondary">{{ c.blurb }}</p>
        <p v-if="c.service?.message && c.service.status === 'error'" class="mt-2 text-xs text-danger" role="alert">{{ c.service.message }}</p>

        <footer class="mt-4 flex flex-wrap gap-2">
          <template v-if="c.service?.status === 'not_installed'">
            <BaseButton :variant="c.chosen ? 'primary' : 'secondary'" size="sm" :disabled="locked" @click="services.requestInstall(c.id)">Install {{ c.label }}</BaseButton>
            <BaseButton v-if="!c.chosen" size="sm" :disabled="locked" @click="settings.webServer = c.id">Use this one</BaseButton>
          </template>
          <template v-else>
            <BaseButton v-if="!c.chosen" variant="primary" size="sm" :disabled="locked" @click="services.switchWebServer(c.id)">Use {{ c.label }}</BaseButton>
            <BaseButton v-else-if="c.service?.status === 'running'" size="sm" :disabled="locked" @click="services.stop(c.id)">
              <Square :size="12" aria-hidden="true" /> Stop
            </BaseButton>
            <BaseButton v-else variant="primary" size="sm" :disabled="locked || c.service?.status === 'installing'" @click="services.start(c.id)">
              <Play :size="12" aria-hidden="true" /> Start
            </BaseButton>
          </template>
        </footer>
      </section>
    </div>
  </PageContainer>
</template>
