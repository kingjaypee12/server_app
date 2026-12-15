<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { Plus, SquareTerminal, X } from "lucide-vue-next";
import "@xterm/xterm/css/xterm.css";
import BaseButton from "../components/common/BaseButton.vue";
import EmptyState from "../components/common/EmptyState.vue";
import PageContainer from "../components/layout/PageContainer.vue";
import { useTerminalsStore } from "../stores/terminals";

const store = useTerminalsStore();
const host = ref<HTMLElement>();
let observer: ResizeObserver | undefined;

/** Show the active tab's xterm inside the host element and fit it to the available space. */
async function show() {
  await nextTick();
  const el = host.value;
  const tab = store.tabs.find((t) => t.key === store.activeKey);
  if (!el) return;
  el.replaceChildren();
  if (!tab) return;
  if (tab.term.element) el.appendChild(tab.term.element);
  else tab.term.open(el);
  fitActive();
  tab.term.focus();
}

function fitActive() {
  const tab = store.tabs.find((t) => t.key === store.activeKey);
  if (!tab || !host.value || host.value.clientWidth === 0) return;
  try {
    tab.fit.fit();
  } catch {
    /* not laid out yet; the next resize will fit it */
  }
}

onMounted(() => {
  void show();
  if (host.value) {
    observer = new ResizeObserver(() => fitActive());
    observer.observe(host.value);
  }
  // Visiting the page with nothing open is the common "I want a terminal" case.
  if (store.tabs.length === 0) void store.openTab();
});
onBeforeUnmount(() => observer?.disconnect());
watch(() => [store.activeKey, store.tabs.length], show);
</script>

<template>
  <Teleport to="#header-actions">
    <BaseButton variant="primary" @click="store.openTab()"><Plus :size="14" aria-hidden="true" /> New Terminal</BaseButton>
  </Teleport>

  <PageContainer>
    <div class="flex h-[calc(100vh-11rem)] min-h-80 flex-col overflow-hidden rounded-card border border-border-subtle bg-app-bg">
      <div v-if="store.tabs.length" role="tablist" class="flex shrink-0 items-center gap-1 border-b border-border-subtle px-2 py-1.5">
        <div
          v-for="t in store.tabs"
          :key="t.key"
          class="flex items-center rounded-control text-[13px]"
          :class="t.key === store.activeKey ? 'bg-panel-hover text-text-primary' : 'text-text-secondary hover:bg-panel-hover'"
        >
          <button
            type="button"
            role="tab"
            :aria-selected="t.key === store.activeKey"
            class="flex items-center gap-1.5 py-1 pl-2.5 pr-1"
            @click="store.activeKey = t.key"
          >
            <SquareTerminal :size="13" aria-hidden="true" />
            <span :class="t.exited && 'line-through opacity-60'">{{ t.title }}</span>
          </button>
          <button
            type="button"
            class="rounded-control p-1 hover:text-text-primary"
            :aria-label="`Close terminal ${t.title}`"
            @click="store.closeTab(t.key)"
          >
            <X :size="12" aria-hidden="true" />
          </button>
        </div>
      </div>
      <div v-show="store.tabs.length" ref="host" class="min-h-0 flex-1 p-2" />
      <EmptyState
        v-if="store.tabs.length === 0"
        compact
        :icon="SquareTerminal"
        title="No terminals open"
        description="Open one here, or from the terminal button on a site."
      />
    </div>
  </PageContainer>
</template>
