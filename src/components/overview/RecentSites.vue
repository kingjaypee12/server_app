<script setup lang="ts">
import { Globe } from "lucide-vue-next";
import EmptyState from "../common/EmptyState.vue";
import StatusBadge from "../common/StatusBadge.vue";
import type { SiteSummary } from "../../types/site";
import { SITE_TYPE_LABELS as TYPE_LABELS } from "../../utils/siteLabels";

defineProps<{ sites: SiteSummary[] }>();
defineEmits<{ open: [site: SiteSummary] }>();
</script>

<template>
  <EmptyState
    v-if="sites.length === 0"
    compact
    :icon="Globe"
    title="No sites yet"
    description="Sites you add appear here. Use Add Site on the Sites page."
  />
  <ul v-else class="divide-y divide-border-subtle">
    <li v-for="site in sites" :key="site.id" class="flex items-center gap-3 px-4 py-2.5">
      <div class="min-w-0 flex-1">
        <button
          class="block max-w-full truncate text-left text-[13px] font-medium text-accent-lime hover:underline"
          :title="`Open https://${site.domain}`"
          @click="$emit('open', site)"
        >
          {{ site.domain }}
        </button>
        <p class="truncate text-xs text-text-secondary">
          {{ TYPE_LABELS[site.type] }}<template v-if="site.phpVersion"> · PHP {{ site.phpVersion }}</template>
          <template v-if="site.message"> · {{ site.message }}</template>
        </p>
      </div>
      <StatusBadge :status="site.status" class="shrink-0" />
    </li>
  </ul>
</template>
