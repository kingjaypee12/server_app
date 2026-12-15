<script setup lang="ts">
import { Hammer } from "lucide-vue-next";
import { useRoute, useRouter } from "vue-router";
import BaseButton from "../components/common/BaseButton.vue";
import EmptyState from "../components/common/EmptyState.vue";
import PageContainer from "../components/layout/PageContainer.vue";

const route = useRoute();
const router = useRouter();
</script>

<template>
  <PageContainer>
    <div class="rounded-card border border-border-subtle bg-panel-bg">
      <EmptyState
        :icon="Hammer"
        :title="`${route.meta.title} is not redesigned yet`"
        :description="`This page arrives in milestone ${route.meta.milestone}. Everything that already works is available in the Classic view.`"
      >
        <BaseButton @click="router.push('/legacy')">Open Classic view</BaseButton>
      </EmptyState>
    </div>
  </PageContainer>
</template>
