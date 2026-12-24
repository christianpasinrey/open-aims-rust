<script setup lang="ts">
import { Head, Link, router, useForm } from '@inertiajs/vue3';
import {
    Bot,
    Copy,
    KeyRound,
    MessageCircleQuestion,
    MoreHorizontal,
    Plus,
    User as UserIcon,
    Webhook,
} from 'lucide-vue-next';
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import { toast } from 'vue-sonner';
import PriorityIcon from '@/components/repo/PriorityIcon.vue';
import StatusIcon from '@/components/repo/StatusIcon.vue';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';

type QueueIssue = {
    identifier: string;
    title: string;
    priority: number;
    state: { name: string; type: string; color: string } | null;
    waiting_since: string | null;
};

type Agent = {
    id: number;
    name: string;
    is_agent: boolean;
    avatar: string | null;
    description: string | null;
    last_seen_at: string | null;
    webhook_url: string | null;
    working: QueueIssue[];
    waiting: QueueIssue[];
    in_review: QueueIssue[];
    queued: QueueIssue[];
};

type Secret = {
    agent_id: number;
    agent: string;
    kind: 'token' | 'webhook_secret';
    value: string;
};

const props = defineProps<{
    agents: Agent[];
    people: Agent[];
    instructions: string | null;
    can_manage: boolean;
    password_confirmed: boolean;
    mcp_url: string;
}>();

// The secret arrives once as flash data; it is never sent again.
const secret = ref<Secret | null>(null);
let stopListening: (() => void) | null = null;

onMounted(() => {
    stopListening = router.on('flash', (event) => {
        const data = (event as CustomEvent).detail?.flash?.agent_secret as
            | Secret
            | undefined;

        if (data) {
            secret.value = data;
        }
    });
});
onBeforeUnmount(() => stopListening?.());

function needsConfirm(): boolean {
    if (props.password_confirmed) {
        return false;
    }

    toast.message('Confirma tu contraseña y vuelve a pulsar.');
    window.location.assign('/agents/confirm-password');

    return true;
}

// The board: one lane per teammate, agents first.
const filter = ref<'all' | 'agents' | 'people'>('all');
const lanes = computed<Agent[]>(() => {
    if (filter.value === 'agents') {
        return props.agents;
    }

    if (filter.value === 'people') {
        return props.people;
    }

    return [...props.agents, ...props.people];
});
const totals = computed(() => {
    const all = [...props.agents, ...props.people];

    return {
        working: all.reduce((n, a) => n + a.working.length, 0),
        queued: all.reduce((n, a) => n + a.queued.length, 0),
        waiting: all.reduce((n, a) => n + a.waiting.length, 0),
    };
});

function initials(name: string): string {
    return name
        .split(/\s+/)
        .slice(0, 2)
        .map((w) => w[0] ?? '')
        .join('')
        .toUpperCase();
}

// Share of the lane's load, for the little bar under each name.
function loadBar(a: Agent) {
    const total =
        a.working.length +
        a.queued.length +
        a.waiting.length +
        a.in_review.length;

    return total === 0
        ? null
        : {
              total,
              waiting: (a.waiting.length / total) * 100,
              working: (a.working.length / total) * 100,
              queued: (a.queued.length / total) * 100,
          };
}

const createOpen = ref(false);
const createForm = useForm({ name: '', description: '' });

function openCreate() {
    if (needsConfirm()) {
        return;
    }

    createOpen.value = true;
}

function submitCreate() {
    createForm.post('/agents', {
        preserveScroll: true,
        onSuccess: () => {
            createOpen.value = false;
            createForm.reset();
        },
    });
}

function newToken(agent: Agent) {
    if (needsConfirm()) {
        return;
    }

    router.post(`/agents/${agent.id}/token`, {}, { preserveScroll: true });
}

function revokeTokens(agent: Agent) {
    if (
        !confirm(
            `¿Revocar todos los tokens de «${agent.name}»? Dejará de poder conectarse hasta que generes otro.`,
        )
    ) {
        return;
    }

    router.post(`/agents/${agent.id}/revoke`, {}, { preserveScroll: true });
}

function disableAgent(agent: Agent) {
    if (
        !confirm(
            `¿Desactivar «${agent.name}»? Se revocan sus tokens; su historial se conserva.`,
        )
    ) {
        return;
    }

    router.delete(`/agents/${agent.id}`, { preserveScroll: true });
}

const webhookAgent = ref<Agent | null>(null);
const webhookForm = useForm({ webhook_url: '' });

function openWebhook(agent: Agent) {
    if (needsConfirm()) {
        return;
    }

    webhookForm.webhook_url = agent.webhook_url ?? '';
    webhookAgent.value = agent;
}

function submitWebhook() {
    if (!webhookAgent.value) {
        return;
    }

    webhookForm.put(`/agents/${webhookAgent.value.id}/webhook`, {
        preserveScroll: true,
        onSuccess: () => (webhookAgent.value = null),
    });
}

const instructionsForm = useForm({ instructions: props.instructions ?? '' });

function saveInstructions() {
    instructionsForm.put('/agents-instructions', { preserveScroll: true });
}

function claudeCommand(token: string): string {
    return `claude mcp add --transport http aims ${props.mcp_url} --header "Authorization: Bearer ${token}"`;
}

function copy(text: string) {
    navigator.clipboard
        ?.writeText(text)
        .then(() => toast.success('Copiado'))
        .catch(() => toast.error('No se ha podido copiar'));
}

function lastSeen(iso: string | null): string {
    if (!iso) {
        return 'Nunca se ha conectado';
    }

    const m = Math.floor((Date.now() - new Date(iso).getTime()) / 60000);

    if (m < 2) {
        return 'Conectado ahora';
    }

    if (m < 60) {
        return `Conectado hace ${m} min`;
    }

    const h = Math.floor(m / 60);

    return h < 24
        ? `Conectado hace ${h} h`
        : `Conectado hace ${Math.floor(h / 24)} d`;
}
</script>

<template>
    <Head title="Equipo y agentes" />

    <div class="flex h-full flex-1 flex-col overflow-hidden">
        <header
            class="flex shrink-0 items-center gap-3 border-b border-border px-5 py-3"
        >
            <Bot class="size-4 text-muted-foreground" />
            <h1 class="text-[13px] font-medium">Equipo y agentes</h1>
            <Button
                v-if="can_manage"
                size="sm"
                class="ml-auto h-8"
                data-test="agents-new"
                @click="openCreate"
            >
                <Plus class="size-3.5" /> Nuevo agente
            </Button>
        </header>

        <div class="flex-1 overflow-y-auto">
            <div class="w-full space-y-5 px-4 py-5 md:px-6">
                <!-- How it works, until there is an agent -->
                <section
                    v-if="!agents.length"
                    class="rounded-lg border border-dashed border-border p-6"
                >
                    <h2 class="text-[15px] font-medium">
                        Dirige tareas a agentes de IA
                    </h2>
                    <ol
                        class="mt-3 list-decimal space-y-1.5 pl-5 text-[13.5px] text-muted-foreground"
                    >
                        <li>
                            Crea un agente (por ejemplo «Claude Code» o «Grok»):
                            AIMS le da su propio token.
                        </li>
                        <li>
                            Asígnale tareas como a cualquier persona, desde la
                            web o pidiéndoselo a otro agente.
                        </li>
                        <li>
                            El agente pide trabajo con
                            <code class="font-mono">issues-next</code>: recibe
                            la siguiente tarea lista, con estas instrucciones.
                        </li>
                        <li>
                            Si duda, pregunta con
                            <code class="font-mono">issues-ask</code> y te
                            aparece en la Bandeja para que respondas.
                        </li>
                    </ol>
                    <p
                        v-if="!can_manage"
                        class="mt-3 text-[13px] text-muted-foreground"
                    >
                        Los agentes los crea un administrador del espacio.
                    </p>
                </section>

                <!-- Totals + filter -->
                <div class="flex flex-wrap items-center gap-2">
                    <div
                        class="flex rounded-lg border border-border p-0.5 text-[13px]"
                        role="tablist"
                    >
                        <button
                            v-for="f in [
                                { key: 'all', label: 'Todos' },
                                {
                                    key: 'agents',
                                    label: `Agentes ${agents.length}`,
                                },
                                {
                                    key: 'people',
                                    label: `Personas ${people.length}`,
                                },
                            ] as const"
                            :key="f.key"
                            type="button"
                            role="tab"
                            :aria-selected="filter === f.key"
                            class="min-h-9 rounded-md px-3"
                            :class="
                                filter === f.key
                                    ? 'bg-muted font-medium text-foreground'
                                    : 'text-muted-foreground hover:text-foreground'
                            "
                            @click="filter = f.key"
                        >
                            {{ f.label }}
                        </button>
                    </div>
                    <div
                        class="ml-auto flex flex-wrap gap-3 text-[12.5px] text-muted-foreground"
                    >
                        <span
                            v-if="totals.waiting"
                            class="font-medium text-brand"
                            >{{ totals.waiting }}
                            {{
                                totals.waiting === 1
                                    ? 'pregunta esperando'
                                    : 'preguntas esperando'
                            }}</span
                        >
                        <span>{{ totals.working }} en curso</span>
                        <span>{{ totals.queued }} en cola</span>
                    </div>
                </div>

                <!-- One lane per teammate -->
                <div
                    class="-mx-4 flex snap-x scroll-px-4 gap-3 overflow-x-auto px-4 pb-2 md:mx-0 md:grid md:grid-cols-[repeat(auto-fill,minmax(280px,1fr))] md:items-start md:overflow-visible md:px-0 md:pb-0"
                >
                    <section
                        v-for="lane in lanes"
                        :key="lane.id"
                        class="flex w-[300px] min-w-0 shrink-0 snap-start flex-col rounded-xl border bg-card md:w-auto"
                        :class="
                            lane.waiting.length
                                ? 'border-brand/50 shadow-[0_0_0_1px_var(--color-brand)]/20'
                                : 'border-border'
                        "
                        :data-test="`lane-${lane.id}`"
                    >
                        <header class="border-b border-border p-3">
                            <div class="flex items-center gap-2.5">
                                <span
                                    class="relative flex size-10 shrink-0 items-center justify-center overflow-hidden rounded-full text-[13px] font-semibold"
                                    :class="
                                        lane.is_agent
                                            ? 'bg-agent/15 text-agent'
                                            : 'bg-muted text-foreground'
                                    "
                                >
                                    <Bot v-if="lane.is_agent" class="size-5" />
                                    <img
                                        v-else-if="lane.avatar"
                                        :src="lane.avatar"
                                        alt=""
                                        class="size-full object-cover"
                                    />
                                    <template v-else>{{
                                        initials(lane.name)
                                    }}</template>
                                </span>
                                <div class="min-w-0 flex-1">
                                    <div
                                        class="flex items-center gap-1.5 truncate text-[14px] font-medium"
                                    >
                                        {{ lane.name }}
                                        <span
                                            v-if="lane.is_agent"
                                            class="rounded bg-agent/15 px-1.5 text-[10.5px] font-medium text-agent"
                                            >agente</span
                                        >
                                    </div>
                                    <div
                                        class="truncate text-[12px] text-muted-foreground"
                                    >
                                        <template v-if="lane.is_agent">
                                            {{ lastSeen(lane.last_seen_at) }}
                                            <template v-if="lane.webhook_url">
                                                · webhook</template
                                            >
                                        </template>
                                        <template v-else>
                                            <UserIcon
                                                class="inline size-3 align-[-1px]"
                                            />
                                            Persona
                                        </template>
                                    </div>
                                </div>
                                <DropdownMenu
                                    v-if="can_manage && lane.is_agent"
                                >
                                    <DropdownMenuTrigger as-child>
                                        <button
                                            type="button"
                                            class="rounded-md p-2 text-muted-foreground hover:bg-accent hover:text-foreground"
                                            :aria-label="`Acciones de ${lane.name}`"
                                        >
                                            <MoreHorizontal class="size-4" />
                                        </button>
                                    </DropdownMenuTrigger>
                                    <DropdownMenuContent
                                        align="end"
                                        class="w-56"
                                    >
                                        <DropdownMenuItem
                                            @select="newToken(lane)"
                                        >
                                            <KeyRound class="size-3.5" />
                                            Generar token
                                        </DropdownMenuItem>
                                        <DropdownMenuItem
                                            @select="openWebhook(lane)"
                                        >
                                            <Webhook class="size-3.5" />
                                            Webhook…
                                        </DropdownMenuItem>
                                        <DropdownMenuSeparator />
                                        <DropdownMenuItem
                                            @select="revokeTokens(lane)"
                                        >
                                            Revocar tokens
                                        </DropdownMenuItem>
                                        <DropdownMenuItem
                                            class="text-destructive focus:text-destructive"
                                            @select="disableAgent(lane)"
                                        >
                                            Desactivar agente
                                        </DropdownMenuItem>
                                    </DropdownMenuContent>
                                </DropdownMenu>
                            </div>
                            <p
                                v-if="lane.description"
                                class="mt-2 line-clamp-2 text-[12px] text-muted-foreground"
                            >
                                {{ lane.description }}
                            </p>
                            <!-- Load bar -->
                            <div class="mt-2.5">
                                <div
                                    class="flex h-1.5 overflow-hidden rounded-full bg-muted"
                                >
                                    <template v-if="loadBar(lane)">
                                        <span
                                            class="bg-brand"
                                            :style="{
                                                width: `${loadBar(lane)!.waiting}%`,
                                            }"
                                        />
                                        <span
                                            class="bg-warning"
                                            :style="{
                                                width: `${loadBar(lane)!.working}%`,
                                            }"
                                        />
                                        <span
                                            class="bg-muted-foreground/30"
                                            :style="{
                                                width: `${loadBar(lane)!.queued}%`,
                                            }"
                                        />
                                    </template>
                                </div>
                                <div
                                    class="mt-1 text-[11.5px] text-muted-foreground"
                                >
                                    {{
                                        loadBar(lane)
                                            ? `${lane.working.length} en curso · ${lane.queued.length} en cola`
                                            : 'Sin tareas abiertas'
                                    }}
                                </div>
                            </div>
                        </header>

                        <div class="flex-1 space-y-3 p-2">
                            <template
                                v-for="group in [
                                    {
                                        key: 'waiting',
                                        title: 'Pregunta y espera respuesta',
                                        items: lane.waiting,
                                    },
                                    {
                                        key: 'in_review',
                                        title: 'Entregado, por revisar',
                                        items: lane.in_review,
                                    },
                                    {
                                        key: 'working',
                                        title: 'En curso',
                                        items: lane.working,
                                    },
                                    {
                                        key: 'queued',
                                        title: 'En cola',
                                        items: lane.queued,
                                    },
                                ]"
                                :key="group.key"
                            >
                                <div v-if="group.items.length">
                                    <div
                                        class="mb-1 flex items-center gap-1.5 px-1 text-[11px] font-medium tracking-wide uppercase"
                                        :class="
                                            group.key === 'waiting'
                                                ? 'text-brand'
                                                : 'text-muted-foreground'
                                        "
                                    >
                                        <MessageCircleQuestion
                                            v-if="group.key === 'waiting'"
                                            class="size-3.5"
                                        />
                                        {{ group.title }}
                                        <span class="font-normal">{{
                                            group.items.length
                                        }}</span>
                                    </div>
                                    <Link
                                        v-for="(i, idx) in group.items"
                                        :key="i.identifier"
                                        :href="`/issues/${i.identifier}`"
                                        class="mb-1 block rounded-lg border bg-background p-2.5 text-[13px] transition-colors hover:bg-accent"
                                        :class="
                                            group.key === 'waiting'
                                                ? 'border-brand/40'
                                                : group.key === 'in_review'
                                                  ? 'border-success/40'
                                                  : group.key === 'working'
                                                    ? 'border-warning/40'
                                                    : 'border-border'
                                        "
                                    >
                                        <div
                                            class="flex items-center gap-1.5 text-[11.5px] text-muted-foreground"
                                        >
                                            <span
                                                v-if="group.key === 'queued'"
                                                class="w-4 text-center tabular-nums"
                                                >{{ idx + 1 }}</span
                                            >
                                            <PriorityIcon
                                                :priority="i.priority"
                                            />
                                            <StatusIcon
                                                :type="
                                                    i.state?.type ?? 'unstarted'
                                                "
                                                :color="i.state?.color"
                                            />
                                            <span
                                                class="font-mono whitespace-nowrap"
                                                >{{ i.identifier }}</span
                                            >
                                        </div>
                                        <div
                                            class="mt-1 line-clamp-2 leading-snug"
                                        >
                                            {{ i.title }}
                                        </div>
                                    </Link>
                                </div>
                            </template>
                            <p
                                v-if="
                                    !lane.waiting.length &&
                                    !lane.in_review.length &&
                                    !lane.working.length &&
                                    !lane.queued.length
                                "
                                class="px-1 py-6 text-center text-[12.5px] text-muted-foreground/70"
                            >
                                {{
                                    lane.is_agent
                                        ? 'Libre. Asígnale una tarea y la cogerá al pedir trabajo.'
                                        : 'Sin tareas abiertas.'
                                }}
                            </p>
                        </div>
                    </section>
                </div>

                <!-- Standing instructions -->
                <section class="rounded-lg border border-border p-4">
                    <h2 class="text-[13.5px] font-medium">
                        Instrucciones para los agentes
                    </h2>
                    <p class="mt-1 text-[12.5px] text-muted-foreground">
                        Las reciben todos los agentes del espacio con cada tarea
                        (<code class="font-mono">issues-next</code>) y al
                        conectarse (<code class="font-mono">current</code>):
                        cómo trabajáis, convenciones, qué no tocar, cuándo
                        preguntar…
                    </p>
                    <textarea
                        v-model="instructionsForm.instructions"
                        :readonly="!can_manage"
                        rows="8"
                        class="mt-3 w-full rounded-md border border-input bg-background px-3 py-2 font-mono text-[13px]"
                        placeholder="Ej.: Trabaja en una rama por tarea y abre PR contra master. Si dudas, pregunta con issues-ask. Al terminar, entrega con issues-submit: enlace para probarlo, evidencia por criterio y capturas o vídeo. Responde en español."
                        data-test="agents-instructions"
                    />
                    <div v-if="can_manage" class="mt-2 flex justify-end">
                        <Button
                            size="sm"
                            :disabled="
                                instructionsForm.processing ||
                                !instructionsForm.isDirty
                            "
                            @click="saveInstructions"
                        >
                            Guardar instrucciones
                        </Button>
                    </div>
                </section>
            </div>
        </div>

        <!-- Create -->
        <Dialog v-model:open="createOpen">
            <DialogContent class="sm:max-w-[480px]">
                <DialogHeader>
                    <DialogTitle>Nuevo agente</DialogTitle>
                    <DialogDescription>
                        Tendrá su propio token: lo que haga queda a su nombre,
                        no al tuyo.
                    </DialogDescription>
                </DialogHeader>
                <form class="space-y-3" @submit.prevent="submitCreate">
                    <label class="block text-[12.5px] font-medium">
                        Nombre
                        <input
                            v-model="createForm.name"
                            required
                            maxlength="60"
                            placeholder="Claude Code"
                            class="mt-1 h-10 w-full rounded-md border border-input bg-background px-3 text-[14px]"
                        />
                    </label>
                    <p
                        v-if="createForm.errors.name"
                        class="text-[12px] text-destructive"
                    >
                        {{ createForm.errors.name }}
                    </p>
                    <label class="block text-[12.5px] font-medium">
                        Qué hace
                        <input
                            v-model="createForm.description"
                            maxlength="500"
                            placeholder="Desarrolla las tareas en el repo de AIMS"
                            class="mt-1 h-10 w-full rounded-md border border-input bg-background px-3 text-[14px]"
                        />
                    </label>
                    <DialogFooter>
                        <Button type="submit" :disabled="createForm.processing">
                            Crear agente
                        </Button>
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>

        <!-- Webhook -->
        <Dialog
            :open="webhookAgent !== null"
            @update:open="(v: boolean) => !v && (webhookAgent = null)"
        >
            <DialogContent class="sm:max-w-[520px]">
                <DialogHeader>
                    <DialogTitle
                        >Webhook de {{ webhookAgent?.name }}</DialogTitle
                    >
                    <DialogDescription>
                        AIMS hará un POST firmado a esta URL cuando le asignen
                        una tarea o contesten una de sus preguntas. Solo https y
                        servidores públicos. Déjala vacía para quitarlo.
                    </DialogDescription>
                </DialogHeader>
                <form class="space-y-3" @submit.prevent="submitWebhook">
                    <input
                        v-model="webhookForm.webhook_url"
                        type="url"
                        placeholder="https://mi-bot.example.com/aims"
                        class="h-10 w-full rounded-md border border-input bg-background px-3 text-[14px]"
                    />
                    <p
                        v-if="webhookForm.errors.webhook_url"
                        class="text-[12px] text-destructive"
                    >
                        {{ webhookForm.errors.webhook_url }}
                    </p>
                    <DialogFooter>
                        <Button
                            type="submit"
                            :disabled="webhookForm.processing"
                        >
                            Guardar
                        </Button>
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>

        <!-- One-time secret -->
        <Dialog
            :open="secret !== null"
            @update:open="(v: boolean) => !v && (secret = null)"
        >
            <DialogContent class="sm:max-w-[640px]">
                <DialogHeader>
                    <DialogTitle>
                        {{
                            secret?.kind === 'token'
                                ? `Token de ${secret?.agent}`
                                : `Secreto del webhook de ${secret?.agent}`
                        }}
                    </DialogTitle>
                    <DialogDescription>
                        Cópialo ahora: no se volverá a mostrar.
                    </DialogDescription>
                </DialogHeader>

                <template v-if="secret?.kind === 'token'">
                    <div class="space-y-3 text-[13px]">
                        <div>
                            <div class="mb-1 font-medium">
                                Claude Code (en la carpeta del proyecto)
                            </div>
                            <div
                                class="flex items-start gap-2 rounded-md border border-border bg-muted/30 p-2"
                            >
                                <code
                                    class="flex-1 font-mono text-[12px] break-all"
                                    >{{ claudeCommand(secret.value) }}</code
                                >
                                <Button
                                    size="sm"
                                    variant="ghost"
                                    @click="copy(claudeCommand(secret.value))"
                                >
                                    <Copy class="size-3.5" />
                                </Button>
                            </div>
                        </div>
                        <div>
                            <div class="mb-1 font-medium">
                                Grok u otro cliente MCP
                            </div>
                            <div
                                class="space-y-1 rounded-md border border-border bg-muted/30 p-2 font-mono text-[12px] break-all"
                            >
                                <div>URL: {{ mcp_url }}</div>
                                <div class="flex items-start gap-2">
                                    <span class="flex-1"
                                        >Authorization: Bearer
                                        {{ secret.value }}</span
                                    >
                                    <Button
                                        size="sm"
                                        variant="ghost"
                                        @click="copy(`Bearer ${secret.value}`)"
                                    >
                                        <Copy class="size-3.5" />
                                    </Button>
                                </div>
                            </div>
                        </div>
                        <p class="text-[12.5px] text-muted-foreground">
                            Dile al agente: «Llama a
                            <code class="font-mono">current</code> y luego pide
                            trabajo con
                            <code class="font-mono">issues-next</code>».
                        </p>
                    </div>
                </template>
                <template v-else-if="secret">
                    <div
                        class="flex items-start gap-2 rounded-md border border-border bg-muted/30 p-2"
                    >
                        <code class="flex-1 font-mono text-[12px] break-all">{{
                            secret.value
                        }}</code>
                        <Button
                            size="sm"
                            variant="ghost"
                            @click="copy(secret.value)"
                        >
                            <Copy class="size-3.5" />
                        </Button>
                    </div>
                    <p class="text-[12.5px] text-muted-foreground">
                        Cada aviso lleva la cabecera
                        <code class="font-mono">X-AIMS-Signature: t=…,v1=…</code
                        >: HMAC-SHA256 de «t.cuerpo» con este secreto.
                        Compruébala antes de hacer caso al aviso.
                    </p>
                </template>
            </DialogContent>
        </Dialog>
    </div>
</template>
