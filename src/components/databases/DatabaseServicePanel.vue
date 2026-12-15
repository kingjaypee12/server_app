<script setup lang="ts">
import { computed } from "vue";
import { FileText, FolderOpen, Play, RotateCw, ScrollText, Square } from "lucide-vue-next";
import BaseButton from "../common/BaseButton.vue";
import CopyButton from "../common/CopyButton.vue";
import StatusBadge from "../common/StatusBadge.vue";
import type { ServiceSummary } from "../../types/service";

/** Status, address and controls for one database-like service. */
const props = defineProps<{ service: ServiceSummary; disabled?: boolean }>();
defineEmits<{
  start: []; stop: []; restart: []; install: []; logs: []; reveal: [path: string];
}>();

const s = computed(() => props.service);
const installed = computed(() => s.value.status !== "not_installed" && s.value.status !== "installing");
const running = computed(() => s.value.status === "running");
const transitional = computed(() => ["installing", "starting", "stopping"].includes(s.value.status));
const address = computed(() => `127.0.0.1:${s.value.ports[0]}`);
</script>

<template>
  <section class="rounded-card border border-border-subtle bg-panel-bg">
    <div class="flex flex-wrap items-center gap-x-6 gap-y-3 px-5 py-4">
      <div>
        <h2 class="text-[15px] font-semibold">{{ service.name }}</h2>
        <p class="text-xs text-text-secondary">{{ service.description }}</p>
      </div>
      <StatusBadge :status="service.status" />
      <div class="ml-auto flex gap-2">
        <BaseButton v-if="!installed" variant="primary" :loading="service.status === 'installing'" :disabled="disabled" @click="$emit('install')">
          Install
        </BaseButton>
        <template v-else>
          <BaseButton v-if="running" :disabled="disabled" @click="$emit('stop')"><Square :size="12" aria-hidden="true" /> Stop</BaseButton>
          <BaseButton v-else :loading="transitional" :disabled="disabled" @click="$emit('start')">
            <Play v-if="!transitional" :size="12" aria-hidden="true" /> {{ transitional ? "" : "Start" }}
          </BaseButton>
          <BaseButton :disabled="disabled || !running" aria-label="Restart" title="Restart" @click="$emit('restart')"><RotateCw :size="13" aria-hidden="true" /></BaseButton>
        </template>
      </div>
    </div>

    <p v-if="service.status === 'error' && service.message" class="mx-5 mb-3 line-clamp-3 text-xs whitespace-pre-wrap text-danger">{{ service.message }}</p>

    <dl v-if="installed" class="grid grid-cols-[8rem_1fr] items-center gap-y-2.5 border-t border-border-subtle px-5 py-4 text-[13px]">
      <dt class="text-text-secondary">Version</dt>
      <dd>{{ service.activeVersion }}</dd>
      <dt class="text-text-secondary">Host and port</dt>
      <dd class="flex items-center gap-1"><code class="font-mono text-xs">{{ address }}</code><CopyButton :text="address" label="Copy address" /></dd>
      <template v-if="service.dataDir">
        <dt class="text-text-secondary">Data directory</dt>
        <dd class="flex min-w-0 items-center gap-1">
          <code class="truncate font-mono text-xs" :title="service.dataDir">{{ service.dataDir }}</code>
          <BaseButton size="sm" @click="$emit('reveal', service.dataDir)"><FolderOpen :size="13" aria-hidden="true" /> Open</BaseButton>
        </dd>
      </template>
    </dl>
    <p v-else class="border-t border-border-subtle px-5 py-4 text-[13px] text-text-secondary">
      {{ service.name }} is not installed. Install it to see its address, data folder and controls.
    </p>

    <div v-if="installed" class="flex gap-2 border-t border-border-subtle px-5 py-3">
      <BaseButton size="sm" @click="$emit('logs')"><ScrollText :size="13" aria-hidden="true" /> View logs</BaseButton>
      <BaseButton v-if="service.configPath" size="sm" @click="$emit('reveal', service.configPath)"><FileText :size="13" aria-hidden="true" /> Show config file</BaseButton>
    </div>
  </section>
</template>
