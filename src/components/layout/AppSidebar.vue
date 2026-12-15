<script setup lang="ts">
import { Bot, Database, Globe, History, LayoutDashboard, Network, ScrollText, Server, Settings, SquareTerminal } from "lucide-vue-next";

// Order from the spec: Overview, Services, Sites, Databases, Logs. Settings sits at the bottom.
const primary = [
  { to: "/overview", label: "Overview", icon: LayoutDashboard },
  { to: "/services", label: "Services", icon: Server },
  { to: "/sites", label: "Sites", icon: Globe },
  { to: "/web-server", label: "Web Server", icon: Network },
  { to: "/databases", label: "Databases", icon: Database },
  { to: "/ai", label: "AI Models", icon: Bot },
  { to: "/terminal", label: "Terminal", icon: SquareTerminal },
  { to: "/logs", label: "Logs", icon: ScrollText },
];
</script>

<template>
  <!-- Full width normally; collapses to an icon rail on narrow windows. -->
  <aside
    class="flex w-56 shrink-0 flex-col border-r border-border-subtle bg-sidebar-bg max-lg:w-14"
    aria-label="Main"
  >
    <div class="flex h-14 items-center gap-2.5 px-4 max-lg:justify-center max-lg:px-0">
      <div class="grid size-7 place-items-center rounded-lg bg-accent-lime-soft text-accent-lime">
        <Server :size="16" aria-hidden="true" />
      </div>
      <span class="text-[15px] font-semibold tracking-tight max-lg:hidden">ServerApp</span>
    </div>

    <nav class="flex flex-1 flex-col gap-0.5 px-2 py-2">
      <RouterLink
        v-for="item in primary"
        :key="item.to"
        :to="item.to"
        :title="item.label"
        class="nav-item"
        active-class="nav-item-active"
      >
        <component :is="item.icon" :size="18" aria-hidden="true" />
        <span class="max-lg:sr-only">{{ item.label }}</span>
      </RouterLink>
    </nav>

    <div class="flex flex-col gap-0.5 border-t border-border-subtle px-2 py-2">
      <RouterLink to="/legacy" title="Classic view" class="nav-item" active-class="nav-item-active">
        <History :size="18" aria-hidden="true" />
        <span class="max-lg:sr-only">Classic view</span>
        <span class="ml-auto rounded bg-surface-muted px-1.5 py-0.5 text-[10px] text-text-muted max-lg:hidden">
          temporary
        </span>
      </RouterLink>
      <RouterLink to="/settings" title="Settings" class="nav-item" active-class="nav-item-active">
        <Settings :size="18" aria-hidden="true" />
        <span class="max-lg:sr-only">Settings</span>
      </RouterLink>
    </div>
  </aside>
</template>

<style scoped>
.nav-item {
  display: flex;
  align-items: center;
  gap: 0.75rem;
  height: 2.25rem;
  padding: 0 0.75rem;
  border-radius: var(--radius-control);
  color: var(--color-text-secondary);
  font-size: 13px;
  transition: background-color 0.12s, color 0.12s;
}
.nav-item:hover {
  background: var(--color-surface-muted);
  color: var(--color-text-primary);
}
/* Active: subtle lime-tinted background, lime icon, thin lime indicator on the left. */
.nav-item-active {
  background: color-mix(in srgb, var(--color-accent-lime-soft) 55%, transparent);
  color: var(--color-text-primary);
  box-shadow: inset 2px 0 0 var(--color-accent-lime);
}
.nav-item-active :deep(svg) {
  color: var(--color-accent-lime);
}
@media (max-width: 1023px) {
  .nav-item {
    justify-content: center;
    padding: 0;
  }
}
</style>
