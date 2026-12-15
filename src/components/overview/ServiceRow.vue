<script setup lang="ts">
import { computed } from "vue";
import { Bot, Database, FileCode, Network, Play, Server, Square, Zap } from "lucide-vue-next";
import type { Component } from "vue";
import BaseButton from "../common/BaseButton.vue";
import StatusBadge from "../common/StatusBadge.vue";
import type { ServiceSummary } from "../../types/service";
import { isPhpId } from "../../utils/php";

const props = defineProps<{ service: ServiceSummary; disabled?: boolean }>();
defineEmits<{ start: []; stop: []; install: [] }>();

const ICONS: Record<string, Component> = { caddy: Network, php: FileCode, mariadb: Database, postgresql: Database, ollama: Bot, redis: Zap };
const icon = computed(() => ICONS[isPhpId(props.service.id) ? "php" : props.service.id] ?? Server);

const transitional = computed(() => ["starting", "stopping", "updating"].includes(props.service.status));
const detail = computed(() => {
  const s = props.service;
  const parts = [s.activeVersion ? `v${s.activeVersion}` : undefined, s.ports.length ? `port ${s.ports.join(", ")}` : undefined];
  return parts.filter(Boolean).join(" · ");
});
</script>

<template>
  <li class="px-4 py-3">
    <div class="flex items-center gap-3">
      <div class="grid size-9 shrink-0 place-items-center rounded-lg bg-surface-muted text-text-secondary">
        <component :is="icon" :size="18" aria-hidden="true" />
      </div>

      <div class="min-w-0 flex-1">
        <p class="truncate text-[13px] font-medium">{{ service.name }}</p>
        <p class="truncate text-xs text-text-secondary">
          {{ service.description }}<template v-if="detail"> · {{ detail }}</template>
        </p>
      </div>

      <StatusBadge :status="service.status" class="w-28 shrink-0 max-md:hidden" />

      <div class="flex w-24 shrink-0 justify-end">
        <BaseButton
          v-if="service.status === 'not_installed' || service.status === 'installing'"
          size="sm"
          :loading="service.status === 'installing'"
          :disabled="disabled"
          @click="$emit('install')"
        >
          Install
        </BaseButton>
        <BaseButton
          v-else-if="service.status === 'running'"
          size="sm"
          :disabled="disabled"
          :aria-label="`Stop ${service.name}`"
          @click="$emit('stop')"
        >
          <Square :size="12" aria-hidden="true" /> Stop
        </BaseButton>
        <BaseButton
          v-else
          size="sm"
          :loading="transitional"
          :disabled="disabled"
          :aria-label="`Start ${service.name}`"
          @click="$emit('start')"
        >
          <Play v-if="!transitional" :size="12" aria-hidden="true" /> {{ transitional ? "" : service.status === "error" ? "Retry" : "Start" }}
        </BaseButton>
      </div>
    </div>

    <p
      v-if="service.status === 'error' && service.message"
      class="mt-2 ml-12 line-clamp-2 text-xs whitespace-pre-wrap text-danger"
      :title="service.message"
    >
      {{ service.message }}
    </p>
  </li>
</template>
