<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { Bot, Download, Trash2 } from "lucide-vue-next";
import BaseButton from "../components/common/BaseButton.vue";
import ConfirmDialog from "../components/common/ConfirmDialog.vue";
import CopyButton from "../components/common/CopyButton.vue";
import EmptyState from "../components/common/EmptyState.vue";
import ErrorState from "../components/common/ErrorState.vue";
import LoadingState from "../components/common/LoadingState.vue";
import ProgressBar from "../components/common/ProgressBar.vue";
import DatabaseServicePanel from "../components/databases/DatabaseServicePanel.vue";
import PageContainer from "../components/layout/PageContainer.vue";
import ServiceLogsDialog from "../components/services/ServiceLogsDialog.vue";
import { useAiStore } from "../stores/ai";
import { useServicesStore } from "../stores/services";
import { formatBytes } from "../utils/format";

const services = useServicesStore();
const ai = useAiStore();

const ollama = computed(() => services.byId("ollama"));
const running = computed(() => ollama.value?.status === "running");
const locked = computed(() => services.bulk !== undefined);
const logsOpen = ref(false);

watch(running, (isRunning) => { if (isRunning) void ai.load(); }, { immediate: true });

const SUGGESTIONS = ["llama3.2:3b", "qwen2.5-coder:7b", "phi4-mini", "nomic-embed-text"];
const modelName = ref("");
const formError = ref<string | undefined>();
const validName = computed(() => /^[A-Za-z0-9._:/-]{1,128}$/.test(modelName.value.trim()));

async function pull() {
  const name = modelName.value.trim();
  if (!validName.value || ai.pulling) return;
  formError.value = await ai.pull(name);
  if (!formError.value) modelName.value = "";
}

const deleteTarget = ref<string | undefined>();
async function confirmDelete() {
  const name = deleteTarget.value;
  deleteTarget.value = undefined;
  if (name) await ai.remove(name);
}

const port = computed(() => ollama.value?.ports[0] ?? 11434);
const apiUrl = computed(() => `http://127.0.0.1:${port.value}`);
const openAiUrl = computed(() => `${apiUrl.value}/v1`);
const pullPercent = computed(() => ai.percent(ai.progress));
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
    <div v-else-if="ollama" class="flex flex-col gap-5">
      <DatabaseServicePanel
        :service="ollama"
        :disabled="locked"
        @start="services.start('ollama')"
        @stop="services.stop('ollama')"
        @restart="services.restart('ollama')"
        @install="services.requestInstall('ollama')"
        @logs="logsOpen = true"
        @reveal="services.reveal($event)"
      />
      <p v-if="ollama.status === 'not_installed'" class="-mt-3 text-xs text-text-secondary">
        The Ollama download is large (about 1.7 GB). Models are downloaded separately, from 1 GB to tens of GB each.
      </p>

      <section class="rounded-card border border-border-subtle bg-panel-bg">
        <header class="flex flex-wrap items-center gap-3 border-b border-border-subtle px-5 py-3">
          <h2 class="flex-1 text-[15px] font-semibold">Models</h2>
          <form v-if="running" class="flex items-center gap-2" @submit.prevent="pull">
            <input
              v-model="modelName"
              type="text"
              list="model-suggestions"
              placeholder="llama3.2:3b"
              aria-label="Model to download"
              class="h-8 w-56 rounded-control border border-border-strong bg-app-bg px-2.5 font-mono text-xs text-text-primary"
              autocomplete="off"
              spellcheck="false"
              :disabled="!!ai.pulling"
              @input="formError = undefined"
            />
            <datalist id="model-suggestions"><option v-for="s in SUGGESTIONS" :key="s" :value="s" /></datalist>
            <BaseButton type="submit" variant="primary" :loading="!!ai.pulling" :disabled="!validName">
              <Download v-if="!ai.pulling" :size="13" aria-hidden="true" /> Download
            </BaseButton>
          </form>
        </header>

        <p v-if="formError" class="border-b border-border-subtle px-5 py-2 text-xs text-danger whitespace-pre-wrap">{{ formError }}</p>
        <div v-if="ai.pulling" class="border-b border-border-subtle px-5 py-3">
          <ProgressBar :percent="pullPercent" :label="`Downloading ${ai.pulling}`" />
          <p class="mt-1.5 text-xs text-text-secondary">
            {{ ai.pulling }}: {{ ai.progress?.status }}<template v-if="pullPercent !== undefined"> {{ pullPercent }}%
              ({{ formatBytes(ai.progress?.completedBytes ?? 0) }} of {{ formatBytes(ai.progress?.totalBytes ?? 0) }})</template>
          </p>
        </div>

        <EmptyState
          v-if="!running"
          compact
          :icon="Bot"
          :title="ollama.status === 'not_installed' ? 'Ollama is not installed' : 'Ollama is not running'"
          description="Start Ollama to download and manage models."
        >
          <BaseButton v-if="ollama.status === 'stopped'" variant="primary" @click="services.start('ollama')">Start Ollama</BaseButton>
        </EmptyState>
        <LoadingState v-else-if="ai.loading && ai.models.length === 0" label="Listing models…" />
        <ErrorState v-else-if="ai.error" title="Could not list models" :message="ai.error" @retry="ai.load()" />
        <EmptyState v-else-if="ai.models.length === 0" compact :icon="Bot" title="No models yet" description="Type a model name above, for example llama3.2:3b, and click Download." />
        <ul v-else class="divide-y divide-border-subtle">
          <li v-for="m in ai.models" :key="m.name" class="flex items-center gap-3 px-5 py-2.5">
            <Bot :size="15" class="shrink-0 text-text-secondary" aria-hidden="true" />
            <span class="flex-1 truncate font-mono text-[13px]">{{ m.name }}</span>
            <span class="text-xs text-text-secondary max-md:hidden">{{ [m.parameters, m.quantization].filter(Boolean).join(" · ") }}</span>
            <span class="w-20 text-right text-xs text-text-secondary tabular-nums">{{ formatBytes(m.sizeBytes) }}</span>
            <BaseButton size="sm" :loading="ai.removing === m.name" :disabled="!!ai.removing" :aria-label="`Delete ${m.name}`" title="Delete model" @click="deleteTarget = m.name">
              <Trash2 v-if="ai.removing !== m.name" :size="13" aria-hidden="true" />
            </BaseButton>
          </li>
        </ul>
        <p class="border-t border-border-subtle px-5 py-2.5 text-xs text-text-secondary">
          Models run on your CPU, or on a supported GPU if Ollama finds one. Bigger models need more memory.
        </p>
      </section>

      <section class="rounded-card border border-border-subtle bg-panel-bg">
        <header class="border-b border-border-subtle px-5 py-3"><h2 class="text-[15px] font-semibold">Use it from your apps</h2></header>
        <dl class="grid grid-cols-[10rem_1fr] items-center gap-y-2.5 px-5 py-4 text-[13px]">
          <dt class="text-text-secondary">Ollama API</dt>
          <dd class="flex items-center gap-1"><code class="font-mono text-xs">{{ apiUrl }}</code><CopyButton :text="apiUrl" label="Copy Ollama API address" /></dd>
          <dt class="text-text-secondary">OpenAI-compatible</dt>
          <dd class="flex items-center gap-1"><code class="font-mono text-xs">{{ openAiUrl }}</code><CopyButton :text="openAiUrl" label="Copy OpenAI-compatible address" /></dd>
        </dl>
        <p class="border-t border-border-subtle px-5 py-2.5 text-xs text-text-secondary">
          Point any OpenAI-style client at the second address with any API key. Only programs on this computer can reach it.
        </p>
      </section>
    </div>
  </PageContainer>

  <ServiceLogsDialog :service="logsOpen ? ollama : undefined" @close="logsOpen = false" />
  <ConfirmDialog
    :open="deleteTarget !== undefined"
    :title="`Delete ${deleteTarget ?? 'model'}?`"
    message="The model files are removed from disk. You can download it again later."
    confirm-label="Delete"
    danger
    @confirm="confirmDelete"
    @cancel="deleteTarget = undefined"
  />
</template>
