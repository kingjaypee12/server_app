<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { useRoute } from "vue-router";
import { FolderOpen, ShieldCheck } from "lucide-vue-next";
import BaseButton from "../components/common/BaseButton.vue";
import ProgressBar from "../components/common/ProgressBar.vue";
import CopyButton from "../components/common/CopyButton.vue";
import ErrorState from "../components/common/ErrorState.vue";
import LoadingState from "../components/common/LoadingState.vue";
import PageContainer from "../components/layout/PageContainer.vue";
import StorageSection from "../components/settings/StorageSection.vue";
import { useNotifications } from "../composables/useNotifications";
import { repositories } from "../services/repositories";
import type { RuntimePaths } from "../services/repositories/types";
import { toMessage } from "../services/tauri/commands";
import { useServicesStore } from "../stores/services";
import { useUpdaterStore } from "../stores/updater";
import { WEB_SERVERS, useSettingsStore } from "../stores/settings";
import { hostOf } from "../utils/format";

const settings = useSettingsStore();
const updater = useUpdaterStore();
const services = useServicesStore();
const { notify } = useNotifications();

const SECTIONS = [
  { id: "general", label: "General" },
  { id: "runtime", label: "Runtime directory" },
  { id: "storage", label: "Storage locations" },
  { id: "packages", label: "Package sources" },
  { id: "network", label: "Network and ports" },
  { id: "https", label: "Domains and HTTPS" },
  { id: "startup", label: "Startup behavior" },
  { id: "updates", label: "Updates" },
] as const;
type SectionId = (typeof SECTIONS)[number]["id"];
const route = useRoute();
// The status bar links here with ?section=updates.
const active = ref<SectionId>(SECTIONS.some((s) => s.id === route.query.section) ? (route.query.section as SectionId) : "general");

const paths = ref<RuntimePaths | undefined>();
const pathsError = ref<string | undefined>();
const version = ref<string | undefined>();

async function loadSystem() {
  pathsError.value = undefined;
  try {
    paths.value = await repositories.system.paths();
  } catch (e) {
    pathsError.value = toMessage(e);
  }
  version.value = await repositories.system.version().catch(() => undefined);
}
onMounted(loadSystem);

const pathRows = computed(() =>
  paths.value
    ? [
        ["Root", paths.value.root],
        ["Packages", paths.value.packages],
        ["Data", paths.value.data],
        ["Configuration", paths.value.config],
        ["Logs", paths.value.logs],
        ["Certificates", paths.value.certificates],
        ["Sandbox site", paths.value.sandbox],
      ]
    : [],
);

const trusting = ref(false);
async function trust() {
  trusting.value = true;
  try {
    await repositories.sites.trustHttps();
    notify("success", "Local HTTPS certificate trusted");
  } catch (e) {
    notify("error", `Could not trust the certificate: ${toMessage(e)}`);
  } finally {
    trusting.value = false;
  }
}

const unavailable = "Not available yet";
const WEB_SERVER_IDS = ["caddy", "nginx", "apache"];
/** Every service in start order, so the list matches how they will actually start. */
const STARTUP_ORDER = ["mariadb", "postgresql", "redis", "mailpit", "ollama", "php", "php83", "php85", "caddy", "nginx", "apache"];
const startupServices = computed(() =>
  [...services.services].sort((a, b) => STARTUP_ORDER.indexOf(a.id) - STARTUP_ORDER.indexOf(b.id)),
);
</script>

<template>
  <PageContainer>
    <div class="grid grid-cols-[13rem_1fr] gap-6 max-md:grid-cols-1">
      <nav aria-label="Settings sections" class="flex flex-col gap-0.5 max-md:flex-row max-md:flex-wrap">
        <button
          v-for="s in SECTIONS"
          :key="s.id"
          type="button"
          class="rounded-control px-3 py-1.5 text-left text-[13px] transition-colors"
          :class="active === s.id ? 'bg-accent-lime-soft/55 text-text-primary' : 'text-text-secondary hover:bg-panel-hover hover:text-text-primary'"
          :aria-current="active === s.id ? 'page' : undefined"
          @click="active = s.id"
        >
          {{ s.label }}
        </button>
      </nav>

      <section class="min-w-0 rounded-card border border-border-subtle bg-panel-bg">
        <header class="border-b border-border-subtle px-5 py-3.5">
          <h2 class="text-[15px] font-semibold">{{ SECTIONS.find((s) => s.id === active)?.label }}</h2>
        </header>

        <!-- General -->
        <div v-if="active === 'general'" class="divide-y divide-border-subtle text-[13px]">
          <div class="px-5 py-4">
            <label for="web-server" class="font-medium">Web server</label>
            <select id="web-server" v-model="settings.webServer" class="ml-3 h-8 rounded-control border border-border-strong bg-app-bg px-2 text-[13px]">
              <option v-for="w in WEB_SERVERS" :key="w.id" :value="w.id">{{ w.label }}{{ w.id === "caddy" ? " (default)" : "" }}</option>
            </select>
            <span class="mt-1 block text-xs text-text-secondary">The server Start All uses for your sites. Only one can run at a time because they share ports 80 and 443. Stop the running one before starting another. You can also switch on the Web Server page.</span>
          </div>
          <label class="flex items-start gap-3 px-5 py-4">
            <input v-model="settings.confirmStopAll" type="checkbox" class="mt-0.5" />
            <span>Confirm before stopping all services<span class="block text-xs text-text-secondary">Asks first when you press Stop All.</span></span>
          </label>
          <div class="flex items-start gap-3 px-5 py-4 opacity-60">
            <input type="checkbox" disabled class="mt-0.5" />
            <span>Launch at Windows startup<span class="block text-xs text-text-secondary">{{ unavailable }}</span></span>
          </div>
          <label class="flex items-start gap-3 px-5 py-4">
            <input v-model="settings.closeToTray" type="checkbox" class="mt-0.5" />
            <span>Keep running in the tray when the window is closed<span class="block text-xs text-text-secondary">The window hides and your services keep running. Use the tray icon to reopen it or to quit, which stops all services. When off, closing the window quits the app and stops all services.</span></span>
          </label>
          <div class="px-5 py-4">
            Theme: <span class="text-text-secondary">Dark (the only theme for now)</span>
          </div>
        </div>

        <!-- Runtime directory -->
        <div v-else-if="active === 'runtime'">
          <LoadingState v-if="!paths && !pathsError" label="Reading folders…" />
          <ErrorState v-else-if="pathsError" title="Could not read folders" :message="pathsError" @retry="loadSystem" />
          <template v-else>
            <dl class="grid grid-cols-[9rem_1fr] items-center gap-y-3 px-5 py-4 text-[13px]">
              <template v-for="[label, value] in pathRows" :key="label">
                <dt class="text-text-secondary">{{ label }}</dt>
                <dd class="flex min-w-0 items-center gap-1">
                  <code class="truncate font-mono text-xs" :title="value">{{ value }}</code>
                  <CopyButton :text="value" label="Copy path" />
                  <BaseButton size="sm" :aria-label="`Open ${label} folder`" @click="services.reveal(value)"><FolderOpen :size="13" aria-hidden="true" /></BaseButton>
                </dd>
              </template>
            </dl>
            <p class="border-t border-border-subtle px-5 py-3 text-xs text-text-secondary">The root folder itself cannot be changed. To put the big folders on another drive, use Storage locations.</p>
          </template>
        </div>

        <!-- Storage locations -->
        <StorageSection v-else-if="active === 'storage'" />

        <!-- Package sources -->
        <div v-else-if="active === 'packages'">
          <p class="px-5 pt-4 text-[13px] text-text-secondary">Packages come from a catalog built into this version of ServerApp. Custom sources and catalog refresh are not available yet.</p>
          <table class="mt-3 w-full text-left text-[13px]">
            <thead class="border-y border-border-subtle text-xs text-text-secondary">
              <tr><th class="px-5 py-2 font-medium">Package</th><th class="px-3 py-2 font-medium">Version</th><th class="px-3 py-2 font-medium">Source</th><th class="px-5 py-2 font-medium">Status</th></tr>
            </thead>
            <tbody class="divide-y divide-border-subtle">
              <tr v-for="s in services.services" :key="s.id">
                <td class="px-5 py-2.5">{{ s.name }}</td>
                <td class="px-3 py-2.5">{{ s.availableVersion }}</td>
                <td class="px-3 py-2.5 text-text-secondary">{{ s.sourceUrl ? hostOf(s.sourceUrl) : "Unknown" }}</td>
                <td class="px-5 py-2.5 text-text-secondary">{{ s.status === "not_installed" ? "Not installed" : "Installed" }}<template v-if="s.hasChecksum === false"> · no checksum</template></td>
              </tr>
            </tbody>
          </table>
        </div>

        <!-- Network and ports -->
        <div v-else-if="active === 'network'">
          <table class="w-full text-left text-[13px]">
            <thead class="border-b border-border-subtle text-xs text-text-secondary">
              <tr><th class="px-5 py-2 font-medium">Service</th><th class="px-3 py-2 font-medium">Port</th><th class="px-5 py-2 font-medium">State</th></tr>
            </thead>
            <tbody class="divide-y divide-border-subtle">
              <tr v-for="s in services.services" :key="s.id">
                <td class="px-5 py-2.5">{{ s.name }}</td>
                <td class="px-3 py-2.5 tabular-nums">{{ s.ports.join(", ") }}</td>
                <td class="px-5 py-2.5 text-text-secondary">{{ s.status === "running" ? "In use by ServerApp" : s.status === "not_installed" ? "Not installed" : "Not running" }}</td>
              </tr>
            </tbody>
          </table>
          <p class="border-t border-border-subtle px-5 py-3 text-xs text-text-secondary">
            Ports are fixed for now and cannot be edited here. If a service fails to start because its port is taken, another program is using it. Caddy serves HTTP on port 80; HTTPS sites use Caddy's default HTTPS port.
          </p>
        </div>

        <!-- Domains and HTTPS -->
        <div v-else-if="active === 'https'" class="divide-y divide-border-subtle text-[13px]">
          <div class="px-5 py-4">Local domain suffix: <code class="font-mono text-xs">.test</code> <span class="text-text-secondary">(fixed)</span></div>
          <div class="px-5 py-4">
            <p class="font-medium">Hosts file</p>
            <p class="mt-1 text-xs text-text-secondary">ServerApp adds a marked block to the Windows hosts file when you add or remove a site. Windows asks for administrator permission each time.</p>
          </div>
          <div class="px-5 py-4">
            <p class="font-medium">Certificate authority</p>
            <p class="mt-1 text-xs text-text-secondary">Caddy creates a local certificate authority the first time it runs. Trusting it adds it to your Windows user certificates so browsers accept your .test sites without a warning.</p>
            <BaseButton class="mt-3" :loading="trusting" @click="trust"><ShieldCheck :size="13" aria-hidden="true" /> Trust local certificate</BaseButton>
            <p class="mt-2 text-xs text-text-secondary">Start Caddy at least once before trusting, so the certificate exists.</p>
          </div>
        </div>

        <!-- Startup -->
        <div v-else-if="active === 'startup'" class="text-[13px]">
          <p class="px-5 pt-4 text-xs text-text-secondary">
            Tick the services that should start by themselves when ServerApp opens. They start in a safe order (databases first, web server last) and stop when the app quits, unless tray mode is on in General.
          </p>
          <ul class="mt-3 divide-y divide-border-subtle border-t border-border-subtle">
            <li v-for="s in startupServices" :key="s.id">
              <label class="flex cursor-pointer items-center gap-3 px-5 py-2.5">
                <input
                  type="checkbox"
                  :checked="settings.autoStart.includes(s.id)"
                  @change="settings.setAutoStart(s.id, ($event.target as HTMLInputElement).checked, WEB_SERVER_IDS)"
                />
                <span class="flex-1">{{ s.name.replace(" (FastCGI)", "") }}</span>
                <span v-if="s.status === 'not_installed'" class="text-xs text-text-secondary">Not installed yet</span>
                <span v-else-if="WEB_SERVER_IDS.includes(s.id)" class="text-xs text-text-secondary">Web server (only one)</span>
              </label>
            </li>
          </ul>
          <p class="border-t border-border-subtle px-5 py-3 text-xs text-text-secondary">
            This runs when ServerApp opens, not when Windows starts. Launching ServerApp itself with Windows is {{ unavailable.toLowerCase() }}. Start All still uses the web server chosen in General.
          </p>
        </div>

        <!-- Updates -->
        <div v-else class="divide-y divide-border-subtle text-[13px]">
          <div class="flex flex-wrap items-center gap-3 px-5 py-4">
            <span>ServerApp version: <span class="font-medium">{{ version ?? "unknown" }}</span></span>
            <BaseButton
              v-if="updater.supported"
              size="sm"
              class="ml-auto"
              :loading="updater.state === 'checking'"
              :disabled="updater.busy"
              @click="updater.checkNow(true)"
            >
              Check for updates
            </BaseButton>
          </div>

          <p v-if="!updater.supported" class="px-5 py-4 text-text-secondary">Updates are available in the installed app. This is a browser preview.</p>

          <template v-else>
            <div class="px-5 py-4" aria-live="polite">
              <p v-if="updater.state === 'checking'" class="text-text-secondary">Checking for updates…</p>
              <p v-else-if="updater.state === 'uptodate'" class="text-success">You have the latest version.<span v-if="updater.lastChecked" class="text-text-secondary"> Checked {{ updater.lastChecked.toLocaleTimeString() }}.</span></p>
              <p v-else-if="updater.state === 'error'" class="text-danger">Could not check for updates: {{ updater.error }}</p>
              <p v-else-if="!updater.available" class="text-text-secondary">Press Check for updates to see if a newer version is available.</p>

              <div v-if="updater.available" class="flex flex-col gap-3">
                <p>Version <span class="font-medium text-accent-lime">{{ updater.version }}</span> is available.</p>
                <pre v-if="updater.notes" class="max-h-40 overflow-auto rounded-control bg-app-bg p-3 font-sans text-xs whitespace-pre-wrap text-text-secondary">{{ updater.notes }}</pre>
                <p class="text-xs text-text-secondary">Installing stops your running services, closes ServerApp and starts it again with the new version. Your sites, databases and settings are kept.</p>
                <template v-if="updater.state === 'available'">
                  <div><BaseButton variant="primary" @click="updater.install()">Download and install</BaseButton></div>
                  <p v-if="updater.error" class="text-xs text-danger">{{ updater.error }}</p>
                </template>
                <div v-else class="flex flex-col gap-1.5">
                  <ProgressBar :percent="updater.state === 'installing' ? 100 : updater.percent" label="Update progress" />
                  <p class="text-xs text-text-secondary">{{ updater.state === "installing" ? "Installing… ServerApp restarts when this finishes." : "Downloading…" }}</p>
                </div>
              </div>
            </div>
            <label class="flex items-start gap-3 px-5 py-4">
              <input v-model="settings.autoUpdateCheck" type="checkbox" class="mt-0.5" />
              <span>Check for updates automatically<span class="block text-xs text-text-secondary">When ServerApp opens and every few hours after. It only tells you; nothing is installed until you press Download and install.</span></span>
            </label>
          </template>
        </div>
      </section>
    </div>
  </PageContainer>
</template>
