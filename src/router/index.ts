import { createRouter, createWebHashHistory } from "vue-router";

declare module "vue-router" {
  interface RouteMeta {
    title?: string;
    subtitle?: string;
    /** Which spec milestone will deliver this page (used by the placeholder). */
    milestone?: number;
  }
}

// Hash history works the same in the Tauri webview and in a plain browser.
const router = createRouter({
  history: createWebHashHistory(),
  routes: [
    { path: "/", redirect: "/overview" },
    {
      path: "/overview",
      name: "overview",
      component: () => import("../views/OverviewView.vue"),
      meta: { title: "Overview", subtitle: "Your local development environment" },
    },
    {
      path: "/services",
      name: "services",
      component: () => import("../views/ServicesView.vue"),
      meta: { title: "Services", subtitle: "Install and manage your local development services" },
    },
    {
      path: "/sites",
      name: "sites",
      component: () => import("../views/SitesView.vue"),
      meta: { title: "Sites", subtitle: "Manage your local projects and domains" },
    },
    {
      path: "/web-server",
      name: "web-server",
      component: () => import("../views/WebServerView.vue"),
      meta: { title: "Web Server", subtitle: "Choose Caddy, Nginx or Apache for your sites" },
    },
    {
      path: "/databases",
      name: "databases",
      component: () => import("../views/DatabasesView.vue"),
      meta: { title: "Databases", subtitle: "Database servers and databases" },
    },
    {
      path: "/query",
      name: "query",
      component: () => import("../views/QueryView.vue"),
      meta: { title: "Query", subtitle: "Run SQL, export results and get help from a local AI model" },
    },
    {
      path: "/ai",
      name: "ai",
      component: () => import("../views/AiView.vue"),
      meta: { title: "AI Models", subtitle: "Run language models locally with Ollama" },
    },
    {
      path: "/agents",
      name: "agents",
      component: () => import("../views/AgentsView.vue"),
      meta: { title: "Agents", subtitle: "A team of AI agents for front end, back end, DevOps, testing and security" },
    },
    {
      path: "/terminal",
      name: "terminal",
      component: () => import("../views/TerminalView.vue"),
      meta: { title: "Terminal", subtitle: "Run commands in your project folders" },
    },
    {
      path: "/logs",
      name: "logs",
      component: () => import("../views/LogsView.vue"),
      meta: { title: "Logs", subtitle: "Inspect service and application logs" },
    },
    {
      path: "/settings",
      name: "settings",
      component: () => import("../views/SettingsView.vue"),
      meta: { title: "Settings", subtitle: "Configure ServerApp" },
    },
    {
      path: "/legacy",
      name: "legacy",
      component: () => import("../views/LegacyView.vue"),
      meta: {
        title: "Classic view",
        subtitle: "The original interface: every working feature lives here until its page is redesigned",
      },
    },
    { path: "/:pathMatch(.*)*", redirect: "/overview" },
  ],
});

export default router;
