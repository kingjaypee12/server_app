<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { useRouter } from "vue-router";
import { Archive, Database, FileUp, Plus, TerminalSquare, Zap } from "lucide-vue-next";
import BaseButton from "../components/common/BaseButton.vue";
import ConfirmDialog from "../components/common/ConfirmDialog.vue";
import CopyButton from "../components/common/CopyButton.vue";
import EmptyState from "../components/common/EmptyState.vue";
import ErrorState from "../components/common/ErrorState.vue";
import LoadingState from "../components/common/LoadingState.vue";
import PageContainer from "../components/layout/PageContainer.vue";
import BackupsPanel from "../components/databases/BackupsPanel.vue";
import DatabaseServicePanel from "../components/databases/DatabaseServicePanel.vue";
import ImportSqlDialog from "../components/databases/ImportSqlDialog.vue";
import ServiceLogsDialog from "../components/services/ServiceLogsDialog.vue";
import { formatBytes } from "../utils/format";
import { repositories } from "../services/repositories";
import type { DatabaseBackup } from "../services/repositories/types";
import { useDatabasesStore } from "../stores/databases";
import { useServicesStore } from "../stores/services";

const services = useServicesStore();
const dbs = useDatabasesStore();
const router = useRouter();
const openQuery = (engine: "mariadb" | "postgresql", db: string) => router.push({ name: "query", query: { engine, db } });

type Tab = "mariadb" | "postgresql" | "redis";
const tab = ref<Tab>("mariadb");
const TABS: { id: Tab; label: string }[] = [
  { id: "mariadb", label: "MariaDB" },
  { id: "postgresql", label: "PostgreSQL" },
  { id: "redis", label: "Redis" },
];

const mariadb = computed(() => services.byId("mariadb"));
const redis = computed(() => services.byId("redis"));
const postgres = computed(() => services.byId("postgresql"));
const pgRunning = computed(() => postgres.value?.status === "running");
watch(pgRunning, (running) => { if (running) void dbs.loadPg(); }, { immediate: true });

const pgName = ref("");
const pgFormError = ref<string | undefined>();
const pgValid = computed(() => /^[A-Za-z0-9_]{1,64}$/.test(pgName.value));
async function createPg() {
  if (!pgValid.value || dbs.pgCreating) return;
  pgFormError.value = await dbs.createPg(pgName.value);
  if (!pgFormError.value) pgName.value = "";
}
/** Laravel .env block. PostgreSQL here uses trust auth on localhost, so the password is empty. */
const pgEnv = (db: string) =>
  `DB_CONNECTION=pgsql\nDB_HOST=127.0.0.1\nDB_PORT=${postgres.value?.ports[0] ?? 5432}\nDB_DATABASE=${db}\nDB_USERNAME=postgres\nDB_PASSWORD=`;
const pgUri = (db: string) => `postgresql://postgres@127.0.0.1:${postgres.value?.ports[0] ?? 5432}/${db}`;
const dbRunning = computed(() => mariadb.value?.status === "running");
const locked = computed(() => services.bulk !== undefined);

const logsId = ref<string | undefined>();
const logsService = computed(() => (logsId.value ? services.byId(logsId.value) : undefined));

// Load the list whenever MariaDB becomes (or is) running; show the reason otherwise.
watch(
  dbRunning,
  (running) => {
    if (running) void dbs.load();
  },
  { immediate: true },
);

const importOpen = ref(false);
const restoreTarget = ref<DatabaseBackup | undefined>();
const deleteTarget = ref<DatabaseBackup | undefined>();

// Backups are plain files, so list them even while MariaDB is stopped.
void dbs.loadBackups();

async function revealBackups() {
  const { root } = await repositories.system.paths();
  await services.reveal(`${root}/backups`);
}
async function confirmRestore() {
  const b = restoreTarget.value;
  restoreTarget.value = undefined;
  if (b) await dbs.restore(b.file, b.database);
}
async function confirmDelete() {
  const b = deleteTarget.value;
  deleteTarget.value = undefined;
  if (b) await dbs.removeBackup(b.file);
}

const newName = ref("");
const formError = ref<string | undefined>();
const validName = computed(() => /^[A-Za-z0-9_]{1,64}$/.test(newName.value));
const nameHint = computed(() =>
  newName.value && !validName.value ? "Use letters, numbers and underscores only (max 64)" : undefined,
);

async function create() {
  if (!validName.value || dbs.creating) return;
  formError.value = await dbs.create(newName.value);
  if (!formError.value) newName.value = "";
}

/** Laravel .env block. MariaDB's root user has no password in this setup, so none is shown or invented. */
const envBlock = (db: string) =>
  `DB_CONNECTION=mariadb\nDB_HOST=127.0.0.1\nDB_PORT=${mariadb.value?.ports[0] ?? 3306}\nDB_DATABASE=${db}\nDB_USERNAME=root\nDB_PASSWORD=`;
const uri = (db: string) => `mysql://root@127.0.0.1:${mariadb.value?.ports[0] ?? 3306}/${db}`;
</script>

<template>
  <PageContainer>
    <LoadingState v-if="services.loading" label="Reading your services…" />
    <ErrorState
      v-else-if="services.loadError && services.services.length === 0"
      title="Could not read your services"
      :message="services.loadError"
      @retry="services.load()"
    />
    <div v-else class="flex flex-col gap-5">
      <div class="inline-flex w-fit rounded-control border border-border-subtle bg-panel-bg p-0.5" role="tablist" aria-label="Database service">
        <button
          v-for="t in TABS"
          :key="t.id"
          type="button"
          role="tab"
          :aria-selected="tab === t.id"
          class="rounded-[5px] px-3 py-1 text-[13px] transition-colors"
          :class="tab === t.id ? 'bg-accent-lime-soft text-text-primary' : 'text-text-secondary hover:text-text-primary'"
          @click="tab = t.id"
        >
          {{ t.label }}
        </button>
      </div>

      <!-- MariaDB -->
      <template v-if="tab === 'mariadb' && mariadb">
        <DatabaseServicePanel
          :service="mariadb"
          :disabled="locked"
          @start="services.start('mariadb')"
          @stop="services.stop('mariadb')"
          @restart="services.restart('mariadb')"
          @install="services.requestInstall('mariadb')"
          @logs="logsId = 'mariadb'"
          @reveal="services.reveal($event)"
        />

        <section class="rounded-card border border-border-subtle bg-panel-bg">
          <header class="flex flex-wrap items-center gap-3 border-b border-border-subtle px-5 py-3">
            <h2 class="flex-1 text-[15px] font-semibold">Databases</h2>
            <BaseButton v-if="dbRunning" @click="importOpen = true"><FileUp :size="13" aria-hidden="true" /> Import .sql</BaseButton>
            <form v-if="dbRunning" class="flex items-center gap-2" @submit.prevent="create">
              <input
                v-model="newName"
                type="text"
                placeholder="new_database"
                aria-label="New database name"
                class="h-8 w-44 rounded-control border border-border-strong bg-app-bg px-2.5 font-mono text-xs text-text-primary"
                autocomplete="off"
                spellcheck="false"
                @input="formError = undefined"
              />
              <BaseButton type="submit" variant="primary" :loading="dbs.creating" :disabled="!validName">
                <Plus :size="13" aria-hidden="true" /> Create
              </BaseButton>
            </form>
          </header>
          <p v-if="nameHint || formError" class="border-b border-border-subtle px-5 py-2 text-xs text-danger whitespace-pre-wrap">{{ formError ?? nameHint }}</p>

          <EmptyState
            v-if="!dbRunning"
            compact
            :icon="Database"
            :title="mariadb.status === 'not_installed' ? 'MariaDB is not installed' : 'MariaDB is not running'"
            description="Start MariaDB to list and create databases."
          >
            <BaseButton v-if="mariadb.status === 'stopped'" variant="primary" @click="services.start('mariadb')">Start MariaDB</BaseButton>
          </EmptyState>
          <LoadingState v-else-if="dbs.loading && dbs.names.length === 0" label="Listing databases…" />
          <ErrorState v-else-if="dbs.error" title="Could not list databases" :message="dbs.error" @retry="dbs.load()" />
          <EmptyState v-else-if="dbs.names.length === 0" compact :icon="Database" title="No databases yet" description="Create one above. System databases are hidden." />
          <ul v-else class="divide-y divide-border-subtle">
            <li v-for="name in dbs.names" :key="name" class="flex items-center gap-3 px-5 py-2.5">
              <Database :size="15" class="shrink-0 text-text-secondary" aria-hidden="true" />
              <span class="flex-1 truncate font-mono text-[13px]">{{ name }}</span>
              <span class="hidden truncate font-mono text-xs text-text-muted md:inline">{{ uri(name) }}</span>
              <span class="w-16 shrink-0 text-right text-xs text-text-secondary" title="Data and indexes on disk">{{ formatBytes(dbs.sizes[name] ?? 0) }}</span>
              <BaseButton size="sm" :aria-label="`Query ${name}`" title="Open the query console for this database" @click="openQuery('mariadb', name)">
                <TerminalSquare :size="13" aria-hidden="true" /> Query
              </BaseButton>
              <BaseButton size="sm" :loading="dbs.busy === name" :disabled="!!dbs.busy" :aria-label="`Back up ${name}`" title="Back up" @click="dbs.backup(name)">
                <Archive v-if="dbs.busy !== name" :size="13" aria-hidden="true" />
              </BaseButton>
              <CopyButton :text="uri(name)" label="Copy connection URL" />
              <CopyButton :text="envBlock(name)" label="Copy Laravel .env settings" />
            </li>
          </ul>
          <p class="border-t border-border-subtle px-5 py-2.5 text-xs text-text-secondary">
            Connect as user <code class="font-mono">root</code> with no password (local only). The copy buttons give a connection URL and Laravel <code class="font-mono">.env</code> settings.
          </p>
        </section>

        <BackupsPanel
          :backups="dbs.backups"
          :busy="dbs.busy"
          :percent="dbs.percent"
          :can-restore="dbRunning"
          @restore="restoreTarget = $event"
          @remove="deleteTarget = $event"
          @reveal="revealBackups"
        />
      </template>

      <!-- PostgreSQL -->
      <template v-else-if="tab === 'postgresql' && postgres">
        <DatabaseServicePanel
          :service="postgres"
          :disabled="locked"
          @start="services.start('postgresql')"
          @stop="services.stop('postgresql')"
          @restart="services.restart('postgresql')"
          @install="services.requestInstall('postgresql')"
          @logs="logsId = 'postgresql'"
          @reveal="services.reveal($event)"
        />

        <section class="rounded-card border border-border-subtle bg-panel-bg">
          <header class="flex flex-wrap items-center gap-3 border-b border-border-subtle px-5 py-3">
            <h2 class="flex-1 text-[15px] font-semibold">Databases</h2>
            <form v-if="pgRunning" class="flex items-center gap-2" @submit.prevent="createPg">
              <input
                v-model="pgName"
                type="text"
                placeholder="new_database"
                aria-label="New PostgreSQL database name"
                class="h-8 w-44 rounded-control border border-border-strong bg-app-bg px-2.5 font-mono text-xs text-text-primary"
                autocomplete="off"
                spellcheck="false"
                @input="pgFormError = undefined"
              />
              <BaseButton type="submit" variant="primary" :loading="dbs.pgCreating" :disabled="!pgValid">
                <Plus :size="13" aria-hidden="true" /> Create
              </BaseButton>
            </form>
          </header>
          <p v-if="pgFormError" class="border-b border-border-subtle px-5 py-2 text-xs text-danger whitespace-pre-wrap">{{ pgFormError }}</p>

          <EmptyState
            v-if="!pgRunning"
            compact
            :icon="Database"
            :title="postgres.status === 'not_installed' ? 'PostgreSQL is not installed' : 'PostgreSQL is not running'"
            description="Start PostgreSQL to list and create databases."
          >
            <BaseButton v-if="postgres.status === 'stopped'" variant="primary" @click="services.start('postgresql')">Start PostgreSQL</BaseButton>
          </EmptyState>
          <LoadingState v-else-if="dbs.pgLoading && dbs.pgNames.length === 0" label="Listing databases…" />
          <ErrorState v-else-if="dbs.pgError" title="Could not list databases" :message="dbs.pgError" @retry="dbs.loadPg()" />
          <EmptyState v-else-if="dbs.pgNames.length === 0" compact :icon="Database" title="No databases yet" description="Create one above. The default postgres database and templates are hidden." />
          <ul v-else class="divide-y divide-border-subtle">
            <li v-for="name in dbs.pgNames" :key="name" class="flex items-center gap-3 px-5 py-2.5">
              <Database :size="15" class="shrink-0 text-text-secondary" aria-hidden="true" />
              <span class="flex-1 truncate font-mono text-[13px]">{{ name }}</span>
              <span class="hidden truncate font-mono text-xs text-text-muted md:inline">{{ pgUri(name) }}</span>
              <span class="w-16 shrink-0 text-right text-xs text-text-secondary" title="Size on disk">{{ formatBytes(dbs.pgSizes[name] ?? 0) }}</span>
              <BaseButton size="sm" :aria-label="`Query ${name}`" title="Open the query console for this database" @click="openQuery('postgresql', name)">
                <TerminalSquare :size="13" aria-hidden="true" /> Query
              </BaseButton>
              <CopyButton :text="pgUri(name)" label="Copy connection URL" />
              <CopyButton :text="pgEnv(name)" label="Copy Laravel .env settings" />
            </li>
          </ul>
          <p class="border-t border-border-subtle px-5 py-2.5 text-xs text-text-secondary">
            Connect as user <code class="font-mono">postgres</code> with no password (local only). Backup and import are available for MariaDB only for now.
          </p>
        </section>
      </template>

      <!-- Redis -->
      <template v-else-if="tab === 'redis' && redis">
        <DatabaseServicePanel
          :service="redis"
          :disabled="locked"
          @start="services.start('redis')"
          @stop="services.stop('redis')"
          @restart="services.restart('redis')"
          @install="services.requestInstall('redis')"
          @logs="logsId = 'redis'"
          @reveal="services.reveal($event)"
        />
        <p class="flex items-center gap-2 text-xs text-text-secondary">
          <Zap :size="13" aria-hidden="true" />
          Redis health is the running state above. Key and command tools are not included.
        </p>
      </template>
    </div>
  </PageContainer>

  <ServiceLogsDialog :service="logsService" @close="logsId = undefined" />
  <ImportSqlDialog :open="importOpen" @close="importOpen = false" />
  <ConfirmDialog
    :open="restoreTarget !== undefined"
    :title="`Restore ${restoreTarget?.database ?? ''}?`"
    :message="`Tables in ${restoreTarget?.file ?? 'this backup'} replace tables with the same name in ${restoreTarget?.database ?? 'the database'}. Data added since the backup is lost for those tables.`"
    confirm-label="Restore"
    danger
    @confirm="confirmRestore"
    @cancel="restoreTarget = undefined"
  />
  <ConfirmDialog
    :open="deleteTarget !== undefined"
    title="Delete this backup?"
    :message="`${deleteTarget?.file ?? ''} will be deleted from disk. This cannot be undone.`"
    confirm-label="Delete"
    danger
    @confirm="confirmDelete"
    @cancel="deleteTarget = undefined"
  />
</template>
