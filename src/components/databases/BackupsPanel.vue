<script setup lang="ts">
import { Archive, FolderOpen, RotateCcw, Trash2 } from "lucide-vue-next";
import BaseButton from "../common/BaseButton.vue";
import EmptyState from "../common/EmptyState.vue";
import ProgressBar from "../common/ProgressBar.vue";
import type { DatabaseBackup } from "../../services/repositories/types";
import { formatBytes } from "../../utils/format";

/** Saved .sql dumps with restore and delete. The parent owns the confirmations. */
defineProps<{ backups: DatabaseBackup[]; busy?: string; percent?: number; canRestore: boolean }>();
defineEmits<{ restore: [backup: DatabaseBackup]; remove: [backup: DatabaseBackup]; reveal: [] }>();

const when = (secs: number) => new Date(secs * 1000).toLocaleString();
</script>

<template>
  <section class="rounded-card border border-border-subtle bg-panel-bg">
    <header class="flex items-center gap-3 border-b border-border-subtle px-5 py-3">
      <h2 class="flex-1 text-[15px] font-semibold">Backups</h2>
      <BaseButton size="sm" @click="$emit('reveal')"><FolderOpen :size="13" aria-hidden="true" /> Open folder</BaseButton>
    </header>

    <EmptyState
      v-if="backups.length === 0"
      compact
      :icon="Archive"
      title="No backups yet"
      description="Use the backup button on a database above to save a copy."
    />
    <ul v-else class="divide-y divide-border-subtle">
      <li v-for="b in backups" :key="b.file" class="flex flex-wrap items-center gap-x-3 gap-y-1 px-5 py-2.5">
        <div class="min-w-0 flex-1">
          <p class="truncate font-mono text-[13px]" :title="b.file">{{ b.file }}</p>
          <p class="text-xs text-text-secondary">{{ b.database }} · {{ formatBytes(b.sizeBytes) }} · {{ when(b.createdAt) }}</p>
        </div>
        <BaseButton size="sm" :disabled="!canRestore || !!busy" :loading="busy === b.file" :title="canRestore ? 'Restore into ' + b.database : 'Start MariaDB first'" @click="$emit('restore', b)">
          <RotateCcw :size="13" aria-hidden="true" /> Restore
        </BaseButton>
        <BaseButton size="sm" :disabled="!!busy" :aria-label="`Delete ${b.file}`" title="Delete backup" @click="$emit('remove', b)">
          <Trash2 :size="13" aria-hidden="true" />
        </BaseButton>
        <div v-if="busy === b.file && percent !== undefined" class="w-full">
          <ProgressBar :percent="percent" :label="`Restoring ${b.database}`" />
          <p class="mt-1 text-xs text-text-secondary">Restoring {{ percent }}%</p>
        </div>
      </li>
    </ul>
  </section>
</template>
