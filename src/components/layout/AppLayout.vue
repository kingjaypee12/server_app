<script setup lang="ts">
import { onMounted, onUnmounted, watch } from "vue";
import { useRoute } from "vue-router";
import DiagnosePanel from "../diagnose/DiagnosePanel.vue";
import ToastHost from "../common/ToastHost.vue";
import InstallHost from "../services/InstallHost.vue";
import { useServicesStore } from "../../stores/services";
import { useSettingsStore } from "../../stores/settings";
import { useSitesStore } from "../../stores/sites";
import { useUpdaterStore } from "../../stores/updater";
import AppHeader from "./AppHeader.vue";
import AppSidebar from "./AppSidebar.vue";
import AppStatusBar from "./AppStatusBar.vue";

const route = useRoute();
const servicesStore = useServicesStore();
const sitesStore = useSitesStore();
const updater = useUpdaterStore();
// Created here so the saved close-to-tray choice reaches the backend at startup, on any page.
useSettingsStore();

function refreshAll() {
  void servicesStore.load();
  void sitesStore.load();
}

onMounted(() => {
  refreshAll();
  void servicesStore.startLive();
  void servicesStore.startOnLaunch();
  updater.startAutoCheck();
  // Sites can change in the Classic view; refresh whenever the window regains focus.
  window.addEventListener("focus", refreshAll);
});
onUnmounted(() => {
  servicesStore.stopLive();
  window.removeEventListener("focus", refreshAll);
});

// Cheap refresh on navigation so lists are never stale.
watch(() => route.fullPath, () => void sitesStore.load());
</script>

<template>
  <div class="flex h-full flex-col bg-app-bg">
    <div class="flex min-h-0 flex-1">
      <AppSidebar />
      <div class="flex min-w-0 flex-1 flex-col">
        <AppHeader />
        <main class="min-h-0 flex-1 overflow-y-auto">
          <RouterView />
        </main>
      </div>
    </div>
    <AppStatusBar />
    <DiagnosePanel />
    <ToastHost />
    <InstallHost />
  </div>
</template>
