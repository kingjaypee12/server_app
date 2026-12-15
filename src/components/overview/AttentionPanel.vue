<script setup lang="ts">
import { CircleAlert, TriangleAlert } from "lucide-vue-next";
import { useRouter } from "vue-router";
import BaseButton from "../common/BaseButton.vue";
import type { Issue, IssueAction } from "../../types/activity";

defineProps<{ issues: Issue[] }>();
const router = useRouter();

function perform(action: IssueAction) {
  if (action.run) action.run();
  else if (action.to) void router.push(action.to);
}
</script>

<template>
  <!-- Persistent inline alerts: a toast alone is not enough for a failure (spec section 12). -->
  <section aria-label="Needs attention" class="flex flex-col gap-2">
    <div
      v-for="issue in issues"
      :key="issue.id"
      class="flex items-start gap-3 rounded-card border px-4 py-3"
      :class="issue.severity === 'error' ? 'border-danger/40 bg-danger/10' : 'border-warning/40 bg-warning/10'"
      role="alert"
    >
      <component
        :is="issue.severity === 'error' ? CircleAlert : TriangleAlert"
        :size="18"
        class="mt-0.5 shrink-0"
        :class="issue.severity === 'error' ? 'text-danger' : 'text-warning'"
        aria-hidden="true"
      />
      <div class="min-w-0 flex-1">
        <p class="text-[13px] font-medium">{{ issue.title }}</p>
        <p v-if="issue.detail" class="mt-0.5 line-clamp-3 text-xs whitespace-pre-wrap text-text-secondary" :title="issue.detail">
          {{ issue.detail }}
        </p>
      </div>
      <div class="flex shrink-0 gap-2">
        <BaseButton v-for="a in issue.actions" :key="a.label" size="sm" @click="perform(a)">
          {{ a.label }}
        </BaseButton>
      </div>
    </div>
  </section>
</template>
