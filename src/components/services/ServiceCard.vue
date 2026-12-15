<script setup lang="ts">
import { computed } from "vue";
import type { Component } from "vue";
import {
  Bot, Database, Download, ExternalLink, FileText, FileCode, FolderOpen, Mail, Network, Play, RotateCw, ScrollText, Server, Sparkles, Square, Trash2, Zap,
} from "lucide-vue-next";
import BaseButton from "../common/BaseButton.vue";
import CopyButton from "../common/CopyButton.vue";
import { openExternal } from "../../services/tauri/commands";
import { useDiagnoseStore } from "../../stores/diagnose";
import OverflowMenu, { type MenuItem } from "../common/OverflowMenu.vue";
import StatusBadge from "../common/StatusBadge.vue";
import type { ServiceSummary } from "../../types/service";
import { isPhpId } from "../../utils/php";

const props = defineProps<{ service: ServiceSummary; disabled?: boolean }>();
const emit = defineEmits<{
  start: []; stop: []; restart: []; install: []; logs: []; uninstall: [];
  reveal: [path: string];
}>();

const ICONS: Record<string, Component> = { caddy: Network, php: FileCode, mariadb: Database, postgresql: Database, ollama: Bot, redis: Zap, mailpit: Mail };
/** What to paste into a Laravel project's .env so its mail lands in Mailpit. */
const LARAVEL_MAIL_ENV = "MAIL_MAILER=smtp\nMAIL_HOST=127.0.0.1\nMAIL_PORT=1025\nMAIL_USERNAME=null\nMAIL_PASSWORD=null\nMAIL_ENCRYPTION=null";
const icon = computed(() => ICONS[isPhpId(props.service.id) ? "php" : props.service.id] ?? Server);

const diagnose = useDiagnoseStore();
const s = computed(() => props.service);
const transitional = computed(() => ["installing", "starting", "stopping", "updating"].includes(s.value.status));
const installed = computed(() => s.value.status !== "not_installed" && s.value.status !== "installing");
const running = computed(() => s.value.status === "running");

const menu = computed<MenuItem[]>(() => [
  { key: "logs", label: "View logs", icon: ScrollText },
  { key: "config", label: "Show config file", icon: FileText },
  { key: "data", label: "Open data folder", icon: FolderOpen, disabled: !s.value.dataDir, hint: s.value.dataDir ? undefined : "This service keeps no data" },
  { key: "uninstall", label: "Uninstall…", icon: Trash2, danger: true, disabled: transitional.value || running.value, hint: running.value ? "Stop the service first" : undefined },
]);

function onMenu(key: string) {
  if (key === "logs") emit("logs");
  else if (key === "config" && s.value.configPath) emit("reveal", s.value.configPath);
  else if (key === "data" && s.value.dataDir) emit("reveal", s.value.dataDir);
  else if (key === "uninstall") emit("uninstall");
}
</script>

<template>
  <article class="flex flex-col gap-3 rounded-card border border-border-subtle bg-panel-bg p-4">
    <div class="flex items-start gap-3">
      <div class="grid size-10 shrink-0 place-items-center rounded-lg bg-surface-muted text-text-secondary">
        <component :is="icon" :size="20" aria-hidden="true" />
      </div>
      <div class="min-w-0 flex-1">
        <h3 class="truncate text-[14px] font-semibold">{{ service.name }}</h3>
        <p class="truncate text-xs text-text-secondary">{{ service.description }}</p>
      </div>
      <OverflowMenu v-if="installed" :items="menu" :label="`More actions for ${service.name}`" @select="onMenu" />
    </div>

    <div class="flex items-center justify-between gap-2">
      <StatusBadge :status="service.status" />
      <p class="text-xs text-text-secondary tabular-nums">
        <template v-if="installed">v{{ service.activeVersion }} · port {{ service.ports.join(", ") }}</template>
        <template v-else>v{{ service.availableVersion }} available</template>
      </p>
    </div>

    <p v-if="service.status === 'error' && service.message" class="line-clamp-3 text-xs whitespace-pre-wrap text-danger" :title="service.message">
      {{ service.message }}
    </p>

    <div v-if="service.status === 'error'" class="flex">
      <BaseButton
        size="sm"
        :aria-label="`Ask AI why ${service.name} failed`"
        @click="diagnose.openWith(`${service.name} (service id ${service.id}) failed to start or stopped unexpectedly. Find out why.`)"
      >
        <Sparkles :size="13" aria-hidden="true" /> Ask AI why
      </BaseButton>
    </div>

    <div v-if="installed && service.webUrl" class="flex items-center gap-2 text-xs text-text-secondary">
      <BaseButton size="sm" :disabled="!running" @click="openExternal(service.webUrl!)">
        <ExternalLink :size="13" aria-hidden="true" /> Open inbox
      </BaseButton>
      <span class="ml-auto">Laravel .env</span>
      <CopyButton :text="LARAVEL_MAIL_ENV" label="Copy Laravel mail settings" />
    </div>

    <div class="mt-auto flex gap-2">
      <BaseButton v-if="!installed" class="flex-1" variant="primary" :loading="service.status === 'installing'" :disabled="disabled" @click="emit('install')">
        <Download v-if="service.status !== 'installing'" :size="13" aria-hidden="true" />
        {{ service.status === "installing" ? "Installing…" : "Install" }}
      </BaseButton>
      <template v-else>
        <BaseButton v-if="running" class="flex-1" :disabled="disabled" @click="emit('stop')">
          <Square :size="12" aria-hidden="true" /> Stop
        </BaseButton>
        <BaseButton v-else class="flex-1" :loading="transitional" :disabled="disabled" @click="emit('start')">
          <Play v-if="!transitional" :size="12" aria-hidden="true" />
          {{ transitional ? "" : service.status === "error" ? "Retry" : "Start" }}
        </BaseButton>
        <BaseButton :disabled="disabled || !running" :aria-label="`Restart ${service.name}`" title="Restart" @click="emit('restart')">
          <RotateCw :size="13" aria-hidden="true" />
        </BaseButton>
        <BaseButton :aria-label="`View ${service.name} logs`" title="View logs" @click="emit('logs')">
          <ScrollText :size="13" aria-hidden="true" />
        </BaseButton>
      </template>
    </div>
  </article>
</template>
