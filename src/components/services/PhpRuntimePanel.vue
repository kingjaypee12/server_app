<script setup lang="ts">
import { FileCode, FileText, Play, RotateCw, ScrollText, Square, Trash2, Download } from "lucide-vue-next";
import BaseButton from "../common/BaseButton.vue";
import CopyButton from "../common/CopyButton.vue";
import StatusBadge from "../common/StatusBadge.vue";
import type { ServiceSummary } from "../../types/service";

/** Every PHP version side by side: install, start/stop and inspect each one independently. */
defineProps<{ versions: ServiceSummary[]; disabled?: boolean }>();
defineEmits<{
  start: [id: string]; stop: [id: string]; restart: [id: string]; install: [id: string];
  uninstall: [id: string]; logs: [id: string]; reveal: [path: string];
}>();

const isInstalled = (s: ServiceSummary) => s.status !== "not_installed" && s.status !== "installing";
const isBusy = (s: ServiceSummary) => ["installing", "starting", "stopping", "updating"].includes(s.status);
</script>

<template>
  <section class="rounded-card border border-border-subtle bg-panel-bg">
    <header class="flex items-center gap-2 border-b border-border-subtle px-4 py-3">
      <FileCode :size="16" class="text-text-secondary" aria-hidden="true" />
      <h2 class="text-[15px] font-semibold">PHP versions</h2>
      <p class="ml-auto text-xs text-text-secondary">Each version runs on its own port. Pick one per Laravel site.</p>
    </header>

    <ul class="divide-y divide-border-subtle">
      <li v-for="v in versions" :key="v.id" class="px-4 py-3">
        <div class="flex flex-wrap items-center gap-x-4 gap-y-2">
          <div class="min-w-36">
            <p class="text-[13px] font-medium">{{ v.name.replace(" (FastCGI)", "") }}</p>
            <p class="text-xs text-text-secondary tabular-nums">
              <template v-if="isInstalled(v)">v{{ v.activeVersion }} · 127.0.0.1:{{ v.ports[0] }}</template>
              <template v-else>v{{ v.availableVersion }} available</template>
            </p>
          </div>
          <StatusBadge :status="v.status" class="w-28" />

          <div class="ml-auto flex items-center gap-2">
            <BaseButton v-if="!isInstalled(v)" size="sm" variant="primary" :loading="v.status === 'installing'" :disabled="disabled" @click="$emit('install', v.id)">
              <Download v-if="v.status !== 'installing'" :size="13" aria-hidden="true" /> Install
            </BaseButton>
            <template v-else>
              <BaseButton v-if="v.status === 'running'" size="sm" :disabled="disabled" @click="$emit('stop', v.id)">
                <Square :size="12" aria-hidden="true" /> Stop
              </BaseButton>
              <BaseButton v-else size="sm" :loading="isBusy(v)" :disabled="disabled" @click="$emit('start', v.id)">
                <Play v-if="!isBusy(v)" :size="12" aria-hidden="true" /> {{ isBusy(v) ? "" : v.status === "error" ? "Retry" : "Start" }}
              </BaseButton>
              <BaseButton size="sm" :disabled="disabled || v.status !== 'running'" :aria-label="`Restart ${v.name}`" title="Restart" @click="$emit('restart', v.id)">
                <RotateCw :size="13" aria-hidden="true" />
              </BaseButton>
              <BaseButton size="sm" :aria-label="`View ${v.name} logs`" title="View logs" @click="$emit('logs', v.id)">
                <ScrollText :size="13" aria-hidden="true" />
              </BaseButton>
              <BaseButton v-if="v.configPath" size="sm" :aria-label="`Show ${v.name} config file`" title="Show config file" @click="$emit('reveal', v.configPath)">
                <FileText :size="13" aria-hidden="true" />
              </BaseButton>
              <BaseButton size="sm" :disabled="disabled || isBusy(v) || v.status === 'running'" :title="v.status === 'running' ? 'Stop it first' : 'Uninstall'" :aria-label="`Uninstall ${v.name}`" @click="$emit('uninstall', v.id)">
                <Trash2 :size="13" aria-hidden="true" />
              </BaseButton>
            </template>
          </div>
        </div>

        <p v-if="v.status === 'error' && v.message" class="mt-2 line-clamp-3 text-xs whitespace-pre-wrap text-danger" :title="v.message">{{ v.message }}</p>
        <p v-if="isInstalled(v) && v.exePath" class="mt-2 flex min-w-0 items-center gap-1 text-xs text-text-secondary">
          <code class="truncate font-mono" :title="v.exePath">{{ v.exePath }}</code>
          <CopyButton :text="v.exePath" label="Copy path" />
        </p>
      </li>
    </ul>
  </section>
</template>
