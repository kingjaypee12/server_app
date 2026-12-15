<script setup lang="ts">
import { computed, nextTick, reactive, ref, watch } from "vue";
import {
  CircleAlert, CircleCheck, FileCode, FolderOpen, FolderSearch, Globe, LoaderCircle, Newspaper, Package, Server, TriangleAlert, X,
} from "lucide-vue-next";
import type { Component } from "vue";
import BaseButton from "../common/BaseButton.vue";
import { repositories } from "../../services/repositories";
import type { Detection, NewSite } from "../../services/repositories/types";
import { toMessage } from "../../services/tauri/commands";
import { useServicesStore } from "../../stores/services";
import { useSitesStore } from "../../stores/sites";
import { DEFAULT_PHP } from "../../utils/php";
import { SITE_TYPE_LABELS, domainError, slugify, webRoot } from "../../utils/siteLabels";

/**
 * Four steps with Back/Continue, values kept while moving between them.
 * Laravel and Vue can either be created fresh (Composer / npm run in the backend and their
 * output streams here) or point at a folder that already exists.
 */
const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ close: [] }>();

const sites = useSitesStore();
const services = useServicesStore();

type Kind = "laravel" | "wordpress" | "vue" | "static" | "existing";
const KINDS: { id: Kind; label: string; text: string; icon: Component }[] = [
  { id: "laravel", label: "Laravel", text: "A PHP project served from its public/ folder.", icon: FileCode },
  { id: "wordpress", label: "WordPress", text: "Downloads WordPress and sets up its database. You finish the install in the browser.", icon: Newspaper },
  { id: "vue", label: "Vue", text: "A Vue/Vite project: proxy its dev server or serve its built dist/.", icon: Package },
  { id: "static", label: "Static", text: "A plain folder of HTML, CSS and JavaScript.", icon: Globe },
  { id: "existing", label: "Existing project", text: "Pick a folder and let ServerApp suggest how to serve it.", icon: FolderSearch },
];
const STEPS = ["Project type", "Details", "Networking", "Review"];

function blank() {
  return {
    kind: "laravel" as Kind,
    name: "",
    domain: "",
    domainEdited: false,
    folder: "",
    /** Laravel only: chosen PHP service id ("" = first installed). */
    php: "",
    /** Laravel/Vue only: create a new project, or use an existing folder. */
    mode: "new" as "new" | "existing",
    /** Folder the new project is created inside. */
    parent: "",
    vueMode: "dev" as "dev" | "build",
    port: "5173",
    trust: true,
    // For "existing": the type the user confirmed after detection.
    confirmed: "static" as NewSite["type"],
  };
}
const form = reactive(blank());
const step = ref(0);
const detection = ref<Detection | undefined>();
const detectError = ref<string | undefined>();
const detecting = ref(false);

type Phase = "edit" | "running" | "done" | "failed";
const phase = ref<Phase>("edit");
const failure = ref<string | undefined>();
const stages = ref<{ label: string; state: "pending" | "running" | "done" | "failed" }[]>([]);
const created = ref<NewSite | undefined>();

const dialog = ref<HTMLDialogElement | null>(null);
watch(
  () => props.open,
  (open) => {
    const el = dialog.value;
    if (!el) return;
    if (open && !el.open) {
      Object.assign(form, blank());
      step.value = 0;
      detection.value = undefined;
      detectError.value = undefined;
      phase.value = "edit";
      failure.value = undefined;
      el.showModal();
    }
    if (!open && el.open) el.close();
  },
);

// Suggest <name>.test until the user types their own domain.
watch(
  () => form.name,
  (n) => {
    if (!form.domainEdited) form.domain = slugify(n) ? `${slugify(n)}.test` : "";
  },
);

const scaffoldable = computed(() => form.kind === "laravel" || form.kind === "vue" || form.kind === "wordpress");
/** True when ServerApp will run Composer / npm to create the project. */
const creating = computed(() => scaffoldable.value && form.mode === "new");
const slug = computed(() => slugify(form.name));
const target = computed(() =>
  form.parent.trim() && slug.value ? form.parent.trim().replace(/[\\/]+$/, "") + "\\" + slug.value : "",
);
/** The project folder the site will point at. */
const folderPath = computed(() => (creating.value ? target.value : form.folder.trim()));

/** The site type that will actually be registered. */
const siteType = computed<NewSite["type"]>(() => {
  if (form.kind === "laravel") return "laravel";
  if (form.kind === "wordpress") return "php";
  if (form.kind === "static") return "static";
  // A freshly created Vue project has no dist/ yet, so it is served through its dev server.
  if (form.kind === "vue") return creating.value || form.vueMode === "dev" ? "proxy" : "spa";
  return form.confirmed;
});
const isProxy = computed(() => siteType.value === "proxy");
/** Laravel and PHP/WordPress sites always run PHP, so they get a version picker. */
const needsPhp = computed(() => siteType.value === "laravel" || siteType.value === "php");
const appName = computed(() => (form.kind === "wordpress" ? "WordPress" : siteType.value === "php" ? "This site" : "Laravel"));

async function runDetect() {
  detection.value = undefined;
  detectError.value = undefined;
  if (!form.folder.trim()) return;
  detecting.value = true;
  try {
    const d = await repositories.sites.detect(form.folder.trim());
    detection.value = d;
    if (form.kind === "existing") form.confirmed = d.type;
  } catch (e) {
    detectError.value = toMessage(e);
  } finally {
    detecting.value = false;
  }
}

async function browse() {
  const picked = await repositories.sites.pickFolder();
  if (!picked) return;
  if (creating.value) {
    form.parent = picked;
    return;
  }
  form.folder = picked;
  if (!form.name) form.name = picked.split(/[\\/]/).filter(Boolean).pop() ?? "";
  await runDetect();
}

const portNumber = computed(() => Number(form.port));
const portError = computed(() =>
  isProxy.value && !(Number.isInteger(portNumber.value) && portNumber.value >= 1 && portNumber.value <= 65535)
    ? "Enter a port between 1 and 65535"
    : undefined,
);
const domainProblem = computed(() => {
  const d = domainError(form.domain);
  if (d) return d;
  if (sites.sites.some((s) => s.domain === form.domain)) return `${form.domain} is already used by another site`;
  return undefined;
});
/** A folder is optional only for dev-server proxies. */
const folderProblem = computed(() => {
  if (creating.value) {
    if (!slug.value) return "Enter a project name";
    return form.parent.trim() ? undefined : "Choose where to create the project";
  }
  if (isProxy.value && !form.folder.trim()) return undefined;
  if (!form.folder.trim()) return "Choose the project folder";
  return detectError.value;
});
/** Soft warning: chosen type does not match what the folder looks like. */
const mismatch = computed(() => {
  const d = detection.value;
  if (!d || form.kind === "existing" || creating.value) return undefined;
  if (form.kind === "laravel" && d.type !== "laravel") return "This folder does not look like a Laravel project (no artisan file).";
  if (form.kind === "vue" && form.vueMode === "build" && !d.hasDist) return "No built dist/ folder found. Run the build first or pick dev-server mode.";
  return undefined;
});

const detailsValid = computed(
  () => !!form.name.trim() && !domainProblem.value && !folderProblem.value && !portError.value && !detecting.value,
);

const web = computed(() => services.webServer);
const webName = computed(() => web.value?.name ?? "The web server");
/** PHP versions that can run a Laravel site: only installed ones. */
const phpOptions = computed(() => services.installedPhp);
/** The version that will be used: the user's pick if still installed, else the default, else any installed. */
const phpChoice = computed(
  () =>
    phpOptions.value.find((p) => p.id === form.php) ??
    phpOptions.value.find((p) => p.id === DEFAULT_PHP) ??
    phpOptions.value[0],
);
const phpLabel = (name: string) => name.replace(" (FastCGI)", "");
const runtimeNotes = computed(() => {
  const notes: string[] = [];
  if (!web.value || web.value.status === "not_installed") notes.push(`${webName.value} is not installed. Install it on the Services page for the site to load.`);
  else if (web.value.status !== "running") notes.push(`${webName.value} is not running. Start it on the Services page for the site to load.`);
  if (creating.value && form.kind === "laravel" && !phpChoice.value)
    notes.push("No PHP version is installed. Creating a Laravel project needs one. Install it on the Services page first.");
  if (creating.value && form.kind === "wordpress") {
    const db = services.byId("mariadb");
    if (!db || db.status === "not_installed") notes.push("MariaDB is not installed. WordPress needs a database. Install it on the Services page first.");
    else if (db.status !== "running") notes.push("MariaDB is not running. Start it on the Services page before pressing Create, or the database cannot be made.");
  }
  if (needsPhp.value) {
    if (!phpChoice.value) notes.push(`PHP is not installed. ${appName.value} needs it.`);
    else if (phpChoice.value.status !== "running") notes.push(`${phpLabel(phpChoice.value.name)} is not running. ${appName.value} needs it.`);
  }
  return notes;
});

function next() {
  if (step.value === 1 && !detailsValid.value) return;
  if (step.value < 3) step.value += 1;
}
function back() {
  if (step.value > 0) step.value -= 1;
}

const payload = computed<NewSite>(() => ({
  domain: form.domain,
  type: siteType.value,
  rootPath: folderPath.value,
  port: isProxy.value ? portNumber.value : undefined,
  php: needsPhp.value ? phpChoice.value?.id : undefined,
}));

/** Output lines from Composer / npm, newest last. Capped so a chatty install cannot grow without bound. */
const output = ref<string[]>([]);
const outputEl = ref<HTMLElement | null>(null);
function addLine(text: string) {
  output.value = [...output.value.slice(-399), text];
  void nextTick(() => {
    if (outputEl.value) outputEl.value.scrollTop = outputEl.value.scrollHeight;
  });
}

const push = (label: string) => {
  stages.value = [
    ...stages.value.map((s) => (s.state === "running" ? { ...s, state: "done" as const } : s)),
    { label, state: "running" as const },
  ];
};
const finishCurrent = () => {
  stages.value = stages.value.map((s) => (s.state === "running" ? { ...s, state: "done" as const } : s));
};
const failCurrent = () => {
  stages.value = stages.value.map((s) => (s.state === "running" ? { ...s, state: "failed" as const } : s));
};

async function create() {
  if (phase.value === "running") return; // no duplicate submissions
  phase.value = "running";
  failure.value = undefined;
  output.value = [];
  stages.value = [];
  let scaffolding = false;
  try {
    if (creating.value && (form.kind === "laravel" || form.kind === "vue" || form.kind === "wordpress")) {
      scaffolding = true;
      await repositories.sites.scaffold(form.kind, target.value, phpChoice.value?.id, (p) =>
        p.kind === "stage" ? push(p.label) : addLine(p.text),
      );
      finishCurrent();
      scaffolding = false;
    }
    push("Add site, update the hosts file and Caddy route");
    await sites.add(payload.value);
    finishCurrent();
    created.value = payload.value;
    if (form.trust) {
      push("Trust the local HTTPS certificate");
      try {
        await repositories.sites.trustHttps();
        finishCurrent();
      } catch (e) {
        // The site exists and works; only the browser warning remains. Report it without undoing the site.
        failCurrent();
        failure.value = `The site was created, but the HTTPS certificate could not be trusted: ${toMessage(e)}`;
      }
    }
    phase.value = "done";
  } catch (e) {
    failCurrent();
    failure.value = toMessage(e);
    if (scaffolding)
      failure.value += `\n\nA partly created folder may remain at ${target.value}. Delete it before trying again.`;
    phase.value = "failed";
  }
}

function openSite() {
  const site = sites.sites.find((s) => s.id === created.value?.domain);
  if (site) void sites.open(site);
}
function close() {
  if (phase.value === "running") return;
  emit("close");
}
</script>

<template>
  <dialog
    ref="dialog"
    class="m-auto h-[min(36rem,92vh)] w-[min(44rem,94vw)] flex-col rounded-card border border-border-subtle bg-panel-bg p-0 text-text-primary backdrop:bg-black/60 open:flex"
    @cancel.prevent="close"
  >
    <header class="flex items-center gap-3 border-b border-border-subtle px-5 py-3.5">
      <h2 class="flex-1 text-base font-semibold">New site</h2>
      <button type="button" class="grid size-7 place-items-center rounded-control text-text-secondary hover:bg-panel-hover disabled:opacity-40" aria-label="Close wizard" :disabled="phase === 'running'" @click="close">
        <X :size="15" aria-hidden="true" />
      </button>
    </header>

    <ol v-if="phase === 'edit'" class="flex gap-2 border-b border-border-subtle px-5 py-2.5 text-xs" aria-label="Progress">
      <li v-for="(label, i) in STEPS" :key="label" class="flex items-center gap-1.5" :class="i === step ? 'font-semibold text-text-primary' : i < step ? 'text-accent-lime' : 'text-text-muted'" :aria-current="i === step ? 'step' : undefined">
        <span class="grid size-5 place-items-center rounded-full border text-[11px]" :class="i === step ? 'border-accent-lime bg-accent-lime-soft' : i < step ? 'border-accent-lime' : 'border-border-strong'">{{ i + 1 }}</span>
        {{ label }}
        <span v-if="i < STEPS.length - 1" class="mx-1 h-px w-6 bg-border-strong" aria-hidden="true" />
      </li>
    </ol>

    <div class="min-h-0 flex-1 overflow-y-auto px-5 py-5">
      <!-- Progress / result -->
      <template v-if="phase !== 'edit'">
        <h3 class="text-[15px] font-semibold">
          {{ phase === "running" ? "Creating site…" : phase === "failed" ? "Could not create the site" : "Site created" }}
        </h3>
        <ul class="mt-4 flex flex-col gap-3 text-[13px]">
          <li v-for="s in stages" :key="s.label" class="flex items-center gap-2.5">
            <CircleCheck v-if="s.state === 'done'" :size="16" class="text-success" aria-hidden="true" />
            <CircleAlert v-else-if="s.state === 'failed'" :size="16" class="text-danger" aria-hidden="true" />
            <LoaderCircle v-else-if="s.state === 'running'" :size="16" class="animate-spin text-info" aria-hidden="true" />
            <span v-else class="inline-block size-4 rounded-full border border-text-muted" aria-hidden="true" />
            {{ s.label }}
          </li>
        </ul>
        <div
          v-if="output.length"
          ref="outputEl"
          class="mt-4 max-h-44 overflow-auto rounded-control bg-sidebar-bg p-2.5 font-mono text-[11px] leading-4 text-text-secondary"
          role="log"
          aria-label="Project creation output"
        >
          <div v-for="(line, i) in output" :key="i" class="break-all whitespace-pre-wrap">{{ line }}</div>
        </div>
        <p v-if="phase === 'running'" class="mt-4 text-xs text-text-secondary">
          Creating a project can take a few minutes. Later, Windows may ask for permission to edit the hosts file. Approve it to continue.
        </p>
        <p v-if="failure" class="mt-4 rounded-control p-3 text-xs whitespace-pre-wrap" :class="phase === 'failed' ? 'bg-danger/10 text-danger' : 'bg-warning/10 text-warning'">{{ failure }}</p>
        <p v-if="phase === 'failed'" class="mt-3 text-xs text-text-secondary">The site was not added. If you declined the permission prompt, try again and approve it.</p>
      </template>

      <!-- Step 1 -->
      <template v-else-if="step === 0">
        <h3 class="text-[15px] font-semibold">What kind of project is it?</h3>
        <div class="mt-3 grid grid-cols-2 gap-3 max-sm:grid-cols-1" role="radiogroup" aria-label="Project type">
          <button
            v-for="k in KINDS"
            :key="k.id"
            type="button"
            role="radio"
            :aria-checked="form.kind === k.id"
            class="flex items-start gap-3 rounded-card border p-3.5 text-left transition-colors"
            :class="form.kind === k.id ? 'border-accent-lime bg-accent-lime-soft/40' : 'border-border-subtle hover:bg-panel-hover'"
            @click="form.kind = k.id; if (detection) void runDetect()"
          >
            <component :is="k.icon" :size="20" class="mt-0.5 shrink-0 text-text-secondary" aria-hidden="true" />
            <span><span class="block text-[13px] font-medium">{{ k.label }}</span><span class="block text-xs text-text-secondary">{{ k.text }}</span></span>
          </button>
        </div>
        <p class="mt-4 text-xs text-text-secondary">
          Laravel and Vue projects can be created for you here (Laravel needs PHP installed, Vue needs Node.js), or you can use a folder you already have.
        </p>
      </template>

      <!-- Step 2 -->
      <template v-else-if="step === 1">
        <h3 class="text-[15px] font-semibold">Project details</h3>
        <div class="mt-3 flex flex-col gap-4">
          <label class="flex flex-col gap-1.5 text-[13px]">
            <span class="font-medium">Project name</span>
            <input v-model="form.name" type="text" class="field" placeholder="My blog" autocomplete="off" />
          </label>

          <label class="flex flex-col gap-1.5 text-[13px]">
            <span class="font-medium">Local domain</span>
            <input v-model="form.domain" type="text" class="field" placeholder="my-blog.test" autocomplete="off" spellcheck="false" @input="form.domainEdited = true" />
            <span v-if="form.domain && domainProblem" class="text-xs text-danger">{{ domainProblem }}</span>
            <span v-else class="text-xs text-text-secondary">Must end in .test</span>
          </label>

          <div v-if="scaffoldable" class="flex flex-col gap-2 text-[13px]" role="radiogroup" aria-label="Create or use existing">
            <label class="flex items-center gap-2"><input v-model="form.mode" type="radio" value="new" /> Create a new {{ form.kind === "laravel" ? "Laravel" : form.kind === "wordpress" ? "WordPress" : "Vue" }} {{ form.kind === "wordpress" ? "site" : "project" }} for me</label>
            <label class="flex items-center gap-2"><input v-model="form.mode" type="radio" value="existing" /> Use a folder I already have</label>
          </div>

          <div v-if="form.kind === 'vue' && !creating" class="flex flex-col gap-2 text-[13px]">
            <span class="font-medium">How should Vue be served?</span>
            <label class="flex items-center gap-2"><input v-model="form.vueMode" type="radio" value="dev" /> Dev server (proxy to <code class="font-mono text-xs">npm run dev</code>)</label>
            <label class="flex items-center gap-2"><input v-model="form.vueMode" type="radio" value="build" /> Production build (serve <code class="font-mono text-xs">dist/</code>)</label>
          </div>

          <label v-if="isProxy" class="flex flex-col gap-1.5 text-[13px]">
            <span class="font-medium">Dev server port</span>
            <input v-model="form.port" type="text" inputmode="numeric" class="field w-32" />
            <span v-if="portError" class="text-xs text-danger">{{ portError }}</span>
            <span v-else class="text-xs text-text-secondary">Vite uses 5173 by default. Start the dev server yourself.</span>
          </label>

          <div v-if="creating" class="flex flex-col gap-1.5 text-[13px]">
            <span class="font-medium">Create it inside</span>
            <div class="flex gap-2">
              <input v-model="form.parent" type="text" class="field flex-1 font-mono text-xs" placeholder="C:\projects" spellcheck="false" />
              <BaseButton @click="browse"><FolderOpen :size="14" aria-hidden="true" /> Browse</BaseButton>
            </div>
            <span v-if="target" class="text-xs text-text-secondary">
              New folder: <code class="font-mono">{{ target }}</code>. Nothing existing is overwritten.
            </span>
            <span v-else class="text-xs text-text-secondary">The project gets its own folder named after the project.</span>
            <span v-if="form.kind === 'vue'" class="text-xs text-text-secondary">Needs Node.js. The new project is served through its dev server (<code class="font-mono">npm run dev</code>).</span>
            <span v-else-if="form.kind === 'wordpress'" class="text-xs text-text-secondary">Needs MariaDB running (it gets its own database) and PHP. WordPress is downloaded from wordpress.org and checked against its published checksum.</span>
            <span v-else class="text-xs text-text-secondary">Needs PHP installed. Composer is downloaded automatically the first time.</span>
          </div>

          <div v-else class="flex flex-col gap-1.5 text-[13px]">
            <span class="font-medium">Project folder<template v-if="isProxy"> (optional)</template></span>
            <div class="flex gap-2">
              <input v-model="form.folder" type="text" class="field flex-1 font-mono text-xs" placeholder="C:\projects\my-blog" spellcheck="false" @change="runDetect" />
              <BaseButton @click="browse"><FolderOpen :size="14" aria-hidden="true" /> Browse</BaseButton>
            </div>
            <span v-if="detecting" class="text-xs text-text-secondary">Checking folder…</span>
            <span v-else-if="detectError" class="text-xs text-danger">{{ detectError }}</span>
            <span v-else-if="detection" class="text-xs text-text-secondary">{{ detection.reason }}</span>
            <span v-if="mismatch" class="flex items-center gap-1.5 text-xs text-warning"><TriangleAlert :size="13" aria-hidden="true" />{{ mismatch }}</span>
          </div>

          <div v-if="form.kind === 'existing'" class="flex flex-col gap-1.5 text-[13px]">
            <span class="font-medium">Serve it as</span>
            <select v-model="form.confirmed" class="field w-48">
              <option value="laravel">Laravel</option>
              <option value="php">PHP / WordPress</option>
              <option value="static">Static</option>
              <option value="spa">SPA build</option>
              <option value="proxy">Dev server</option>
            </select>
            <span class="text-xs text-text-secondary">Detection only reads the folder. Confirm or change the suggestion.</span>
          </div>
        </div>
      </template>

      <!-- Step 3 -->
      <template v-else-if="step === 2">
        <h3 class="text-[15px] font-semibold">Runtime and networking</h3>
        <dl class="mt-3 grid grid-cols-[8rem_1fr] gap-y-3 text-[13px]">
          <dt class="text-text-secondary">Web server</dt>
          <dd>{{ webName }} ({{ web?.status === "running" ? "running" : web?.status === "not_installed" ? "not installed" : "stopped" }})</dd>
          <template v-if="needsPhp">
            <dt class="text-text-secondary"><label for="wiz-php">PHP version</label></dt>
            <dd>
              <select v-if="phpOptions.length" id="wiz-php" class="field w-56" :value="phpChoice?.id" @change="form.php = ($event.target as HTMLSelectElement).value">
                <option v-for="p in phpOptions" :key="p.id" :value="p.id">{{ phpLabel(p.name) }} ({{ p.activeVersion }}{{ p.status === "running" ? ", running" : ", not running" }})</option>
              </select>
              <span v-else>No PHP installed</span>
              <span v-if="phpOptions.length" class="mt-1 block text-xs text-text-secondary">Only installed versions are listed. You can change it later from the site's details.</span>
            </dd>
          </template>
          <dt class="text-text-secondary">Hosts entry</dt>
          <dd>
            <span class="block">{{ form.domain }} → 127.0.0.1</span>
            <span class="block text-xs text-warning">Needs Windows administrator permission. You will be asked once, when you press Create.</span>
          </dd>
          <dt class="text-text-secondary">HTTPS</dt>
          <dd>
            <label class="flex items-start gap-2">
              <input v-model="form.trust" type="checkbox" class="mt-0.5" />
              <span>Trust the local certificate so browsers show no warning<span class="block text-xs text-text-secondary">Adds Caddy's local CA to your Windows user certificates.</span></span>
            </label>
          </dd>
        </dl>
        <ul v-if="runtimeNotes.length" class="mt-4 flex flex-col gap-2">
          <li v-for="n in runtimeNotes" :key="n" class="flex gap-2 rounded-control bg-warning/10 p-2.5 text-xs text-warning">
            <TriangleAlert :size="14" class="mt-px shrink-0" aria-hidden="true" />{{ n }}
          </li>
        </ul>
        <p class="mt-4 text-xs text-text-secondary">You can still create the site now and start the services later.</p>
      </template>

      <!-- Step 4 -->
      <template v-else>
        <h3 class="text-[15px] font-semibold">Review</h3>
        <dl class="mt-3 grid grid-cols-[8rem_1fr] gap-y-2.5 text-[13px]">
          <dt class="text-text-secondary">Type</dt><dd>{{ SITE_TYPE_LABELS[siteType] }}</dd>
          <dt class="text-text-secondary">Name</dt><dd>{{ form.name }}</dd>
          <dt class="text-text-secondary">Address</dt><dd>https://{{ form.domain }}</dd>
          <template v-if="folderPath">
            <dt class="text-text-secondary">Folder</dt><dd class="font-mono text-xs break-all">{{ folderPath }}</dd>
            <dt class="text-text-secondary">Web root</dt><dd class="font-mono text-xs break-all">{{ webRoot(siteType, folderPath) }}</dd>
          </template>
          <template v-if="needsPhp && phpChoice"><dt class="text-text-secondary">PHP</dt><dd>{{ phpLabel(phpChoice.name) }}</dd></template>
          <template v-if="isProxy"><dt class="text-text-secondary">Dev server</dt><dd>127.0.0.1:{{ form.port }}</dd></template>
          <dt class="text-text-secondary">HTTPS</dt><dd>{{ form.trust ? "On, certificate will be trusted" : "On, certificate not trusted (browser warning)" }}</dd>
        </dl>
        <p class="mt-4 text-xs font-medium">When you press Create:</p>
        <ul class="mt-1 list-disc pl-5 text-xs text-text-secondary">
          <li v-if="creating && form.kind === 'laravel'">Composer (and a certificate bundle) are downloaded if missing, then a new Laravel project is created in the folder above. This needs internet and can take a few minutes.</li>
          <li v-if="creating && form.kind === 'wordpress'">WordPress is downloaded, a database named after the folder is created in MariaDB (user root, no password), and <code class="font-mono">wp-config.php</code> is filled in. After that, open the site to choose the site title and your admin login. This needs internet.</li>
          <li v-if="creating && form.kind === 'vue'">A new Vue project is created with <code class="font-mono">npm create vite</code> and its packages are installed. This needs internet and can take a few minutes.</li>
          <li>The site is saved and its {{ webName }} route is written{{ web?.status === "running" ? " and reloaded" : "" }}.</li>
          <li>The hosts file is edited. Windows asks for administrator permission.</li>
          <li v-if="form.trust">The local HTTPS certificate is trusted for your Windows user.</li>
          <li>{{ creating ? "Only the new folder is written. Nothing else on disk is touched." : "Your project files are not modified." }}</li>
        </ul>
      </template>
    </div>

    <footer class="flex items-center justify-between gap-2 border-t border-border-subtle px-5 py-3">
      <template v-if="phase === 'edit'">
        <BaseButton :disabled="step === 0" @click="back">Back</BaseButton>
        <div class="flex gap-2">
          <BaseButton @click="close">Cancel</BaseButton>
          <BaseButton v-if="step < 3" variant="primary" :disabled="step === 1 && !detailsValid" @click="next">Continue</BaseButton>
          <BaseButton v-else variant="primary" @click="create">Create site</BaseButton>
        </div>
      </template>
      <template v-else-if="phase === 'running'">
        <span class="text-xs text-text-secondary">This cannot be cancelled once started.</span>
        <BaseButton variant="primary" loading disabled>Creating…</BaseButton>
      </template>
      <template v-else-if="phase === 'failed'">
        <BaseButton @click="close">Close</BaseButton>
        <BaseButton variant="primary" @click="phase = 'edit'">Back to review</BaseButton>
      </template>
      <template v-else>
        <BaseButton @click="close">Done</BaseButton>
        <div class="flex gap-2">
          <BaseButton v-if="created?.rootPath" @click="services.reveal(created.rootPath)"><FolderOpen :size="13" aria-hidden="true" /> Open folder</BaseButton>
          <BaseButton variant="primary" @click="openSite"><Server :size="13" aria-hidden="true" /> Open site</BaseButton>
        </div>
      </template>
    </footer>
  </dialog>
</template>

<style scoped>
.field {
  height: 2rem;
  padding: 0 0.625rem;
  border-radius: var(--radius-control);
  border: 1px solid var(--color-border-strong);
  background: var(--color-app-bg);
  color: var(--color-text-primary);
  font-size: 13px;
}
.field::placeholder {
  color: var(--color-text-muted);
}
</style>
