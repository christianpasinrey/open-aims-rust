<script setup lang="ts">
import { Head, router } from '@inertiajs/vue3';
import {
    Terminal,
    Copy,
    ExternalLink,
    AlertTriangle,
    Trash2,
    Layers,
} from 'lucide-vue-next';
import { computed, defineAsyncComponent, ref } from 'vue';
import { toast } from 'vue-sonner';
import Heading from '@/components/Heading.vue';
import { Button } from '@/components/ui/button';

const ConnectAssistant = defineAsyncComponent(
    () => import('@/components/settings/ConnectAssistant.vue'),
);

const PersonalTokens = defineAsyncComponent(
    () => import('@/components/settings/PersonalTokens.vue'),
);

defineOptions({
    layout: {
        breadcrumbs: [
            { title: 'Ajustes del perfil', href: '/settings/profile' },
            { title: 'Desarrollo', href: '/settings/developer' },
        ],
    },
});

type ConnectedClient = {
    client_id: string;
    name: string;
    kind: string;
    redirect_uri: string | null;
    token_count: number;
    scopes: string[];
    last_authorised_at: string | null;
};

const props = defineProps<{
    mcp: {
        endpoint: string;
        oauth_authorize: string;
        oauth_token: string;
        clients?: ConnectedClient[] | null;
        // Legacy field — older deploys still send `tokens` instead of
        // `clients`. Treated as read-only for backwards compatibility.
        tokens?: Array<{ id: number; name: string; scopes: string[] }> | null;
        connected: boolean;
        status: 'not_connected' | 'connected' | 'not_configured' | 'configured';
    };
}>();

const clients = computed<ConnectedClient[]>(() =>
    Array.isArray(props.mcp.clients) ? props.mcp.clients : [],
);

function fmtDate(iso: string | null): string {
    if (!iso) {
        return '—';
    }

    return new Date(iso).toLocaleString('es-ES', {
        year: 'numeric',
        month: 'short',
        day: 'numeric',
        hour: '2-digit',
        minute: '2-digit',
    });
}

function revokeClient(clientId: string, kind: string) {
    if (
        !confirm(
            `¿Revocar todos los tokens activos de ${kind}? Claude perderá el acceso a AIMS desde ese cliente.`,
        )
    ) {
        return;
    }

    router.delete(
        `/settings/developer/clients/${encodeURIComponent(clientId)}`,
        {
            preserveScroll: true,
        },
    );
}

function keepLatestForClient(clientId: string) {
    router.post(
        `/settings/developer/clients/${encodeURIComponent(clientId)}/keep-latest`,
        {},
        { preserveScroll: true },
    );
}

function dedupeAll() {
    if (
        !confirm(
            '¿Conservar solo el token más reciente de cada cliente y revocar el resto?',
        )
    ) {
        return;
    }

    router.post(
        '/settings/developer/clients/dedupe',
        {},
        { preserveScroll: true },
    );
}

// Re-mounts the token list when the assistant panel mints a token, so it
// shows up there without a reload.
const tokensKey = ref(0);

const copied = ref<string | null>(null);
function copy(value: string, label: string) {
    if (typeof navigator === 'undefined' || !navigator.clipboard) {
        toast.error('El portapapeles no está disponible');

        return;
    }

    navigator.clipboard
        .writeText(value)
        .then(() => {
            copied.value = label;
            toast.success(`Copiado: ${label}`);
            setTimeout(() => (copied.value = null), 1500);
        })
        .catch(() => toast.error('No se ha podido copiar'));
}

const claudeCodeConfig = `{
  "mcpServers": {
    "aims": {
      "type": "http",
      "url": "${props.mcp.endpoint}"
    }
  }
}`;

const claudeCodeCli = `claude mcp add --transport http aims ${props.mcp.endpoint}`;
</script>

<template>
    <Head title="Desarrollo · Ajustes" />

    <h1 class="sr-only">Ajustes de desarrollo</h1>

    <div class="flex flex-col space-y-8">
        <div class="space-y-4">
            <Heading
                variant="small"
                title="Conectar un asistente (MCP)"
                description="Conecta Claude, ChatGPT, Grok u otro asistente a tu espacio de trabajo de AIMS mediante Model Context Protocol. Elige el asistente, sigue los pasos y copia el prompt con las instrucciones."
            />
            <ConnectAssistant
                :endpoint="mcp.endpoint"
                @token-created="tokensKey++"
            />
        </div>

        <Heading
            variant="small"
            title="Claude Desktop y Claude Code"
            description="Detalles de la conexión por OAuth y dispositivos que ya tienen acceso."
        />

        <!-- Status banner -->
        <div
            v-if="mcp.status !== 'connected'"
            class="flex items-start gap-3 rounded-md border border-warning/30 bg-warning/10 px-4 py-3 text-[13px]"
        >
            <AlertTriangle class="mt-0.5 size-4 shrink-0 text-warning" />
            <div class="space-y-1">
                <div class="font-medium text-foreground">Sin conectar</div>
                <p class="text-muted-foreground">
                    Tu cuenta no tiene ningún token MCP activo. Sigue los pasos
                    de abajo: en cuanto autorices desde Claude Desktop o Claude
                    Code, este aviso se pondrá en verde.
                </p>
            </div>
        </div>
        <div
            v-else
            class="space-y-3 rounded-md border border-success/30 bg-success/10 px-4 py-3 text-[13px]"
        >
            <div class="flex items-start gap-3">
                <Terminal class="mt-0.5 size-4 shrink-0 text-success" />
                <div class="space-y-1">
                    <div class="font-medium text-foreground">
                        Conectado · {{ clients.length }}
                        {{
                            clients.length === 1
                                ? 'dispositivo'
                                : 'dispositivos'
                        }}
                    </div>
                    <p class="text-muted-foreground">
                        Claude tiene permiso para operar en este espacio de
                        trabajo desde los dispositivos de abajo.
                    </p>
                </div>
            </div>
        </div>

        <!-- Connected devices table -->
        <section v-if="clients.length" class="space-y-3">
            <div class="flex items-center justify-between">
                <h3 class="text-[13px] font-medium text-foreground">
                    Dispositivos conectados
                </h3>
                <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    class="h-8 gap-1 text-[12px]"
                    @click="dedupeAll"
                >
                    <Layers class="size-3.5" />
                    Conservar el más reciente por dispositivo
                </Button>
            </div>
            <ul class="divide-y divide-border rounded-md border border-border">
                <li
                    v-for="c in clients"
                    :key="c.client_id"
                    class="flex items-center gap-3 px-3 py-2.5 text-[12.5px]"
                >
                    <span
                        class="size-2 shrink-0 rounded-full bg-success"
                    ></span>
                    <div class="min-w-0 flex-1">
                        <div class="flex items-center gap-2 text-foreground">
                            <span class="font-medium">{{ c.kind }}</span>
                            <span
                                v-if="c.platform"
                                class="rounded-full border border-border bg-muted px-2 py-0.5 text-[10.5px] tracking-wide text-muted-foreground uppercase"
                            >
                                {{ c.platform
                                }}<span
                                    v-if="c.browser && c.browser !== 'Other'"
                                >
                                    · {{ c.browser }}</span
                                >
                            </span>
                            <span
                                v-if="c.token_count > 1"
                                class="rounded-full border border-warning/30 bg-warning/10 px-2 py-0.5 text-[10.5px] tracking-wide text-warning uppercase"
                            >
                                {{ c.token_count }} tokens
                            </span>
                        </div>
                        <div class="mt-0.5 text-[11.5px] text-muted-foreground">
                            <span v-if="c.ip" class="font-mono">{{
                                c.ip
                            }}</span>
                            <span v-if="c.ip"> · </span>
                            <span
                                >última autorización:
                                {{ fmtDate(c.last_authorised_at) }}</span
                            >
                        </div>
                    </div>
                    <Button
                        v-if="c.token_count > 1"
                        type="button"
                        variant="ghost"
                        size="sm"
                        class="h-7 text-[12px] text-muted-foreground hover:text-foreground"
                        @click="keepLatestForClient(c.client_id)"
                    >
                        Quitar duplicados
                    </Button>
                    <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        class="h-7 gap-1 text-[12px] text-destructive hover:bg-destructive/10 hover:text-destructive"
                        @click="revokeClient(c.client_id, c.kind)"
                    >
                        <Trash2 class="size-3.5" />
                        Revocar
                    </Button>
                </li>
            </ul>
        </section>

        <!-- Connector URL -->
        <section class="space-y-2">
            <h3 class="text-[13px] font-medium text-foreground">
                URL del conector
            </h3>
            <p class="text-[12.5px] text-muted-foreground">
                Pégala en el diálogo «Add custom connector» / «Add MCP server»
                de Claude Desktop. OAuth se encarga del resto.
            </p>
            <div
                class="flex items-center gap-2 rounded-md border border-border bg-card px-3 py-2 font-mono text-[12.5px]"
            >
                <code class="flex-1 break-all text-foreground">{{
                    mcp.endpoint
                }}</code>
                <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    class="h-7 gap-1 text-[12px]"
                    @click="copy(mcp.endpoint, 'URL')"
                >
                    <Copy class="size-3.5" />
                    Copiar
                </Button>
            </div>
        </section>

        <!-- Claude Desktop -->
        <section class="space-y-3 rounded-md border border-border bg-card p-5">
            <div class="flex items-center justify-between">
                <h3 class="text-[14px] font-semibold text-foreground">
                    Claude Desktop
                </h3>
                <span
                    class="rounded-full border border-border bg-muted px-2 py-0.5 text-[10.5px] font-medium tracking-wide text-muted-foreground uppercase"
                    >Recomendado</span
                >
            </div>
            <p class="text-[12.5px] text-muted-foreground">
                OAuth con un clic desde la interfaz de Claude. Sin editar JSON.
            </p>
            <ol class="space-y-2 text-[13px] text-muted-foreground">
                <li class="flex gap-3">
                    <span
                        class="flex size-5 shrink-0 items-center justify-center rounded-full bg-muted text-[11px] font-semibold text-foreground"
                        >1</span
                    >
                    <span>
                        En Claude, ve a Settings → Connectors →
                        <strong class="text-foreground"
                            >Add custom connector</strong
                        >.
                    </span>
                </li>
                <li class="flex gap-3">
                    <span
                        class="flex size-5 shrink-0 items-center justify-center rounded-full bg-muted text-[11px] font-semibold text-foreground"
                        >2</span
                    >
                    <span>
                        Pega la URL del conector de arriba. Claude detecta
                        automáticamente los endpoints de OAuth.
                    </span>
                </li>
                <li class="flex gap-3">
                    <span
                        class="flex size-5 shrink-0 items-center justify-center rounded-full bg-muted text-[11px] font-semibold text-foreground"
                        >3</span
                    >
                    <span>
                        Aprueba en la pantalla de consentimiento → el conector
                        se pone en verde. Prueba:
                        <em>«Lista las tareas de LAM en En revisión»</em> o
                        <em>«Pasa LAM-275 a En curso»</em>.
                    </span>
                </li>
            </ol>
        </section>

        <!-- Claude Code -->
        <section class="space-y-3 rounded-md border border-border bg-card p-5">
            <h3 class="text-[14px] font-semibold text-foreground">
                Claude Code (CLI / IDE)
            </h3>
            <p class="text-[12.5px] text-muted-foreground">
                Dos opciones. Elige una.
            </p>

            <div class="space-y-2">
                <div
                    class="flex items-center gap-2 text-[12.5px] text-foreground"
                >
                    <span
                        class="flex size-5 items-center justify-center rounded-full bg-brand text-[11px] font-semibold text-brand-foreground"
                        >A</span
                    >
                    <span
                        >Un comando de una línea (usa el almacén MCP integrado
                        de Claude Code)</span
                    >
                </div>
                <div class="relative">
                    <pre
                        class="overflow-x-auto rounded-md border border-border bg-muted/30 px-3 py-2.5 font-mono text-[12px] leading-snug text-foreground"
                        >{{ claudeCodeCli }}</pre
                    >
                    <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        class="absolute top-1.5 right-1.5 h-7 gap-1 text-[12px]"
                        @click="copy(claudeCodeCli, 'comando')"
                    >
                        <Copy class="size-3.5" />
                        Copiar
                    </Button>
                </div>
                <p class="text-[12px] text-muted-foreground">
                    Ejecútalo una vez. La siguiente sesión abre el navegador
                    para dar el consentimiento OAuth y listo: Claude Code puede
                    llamar a
                    <code
                        class="rounded bg-muted px-1 py-0.5 font-mono text-[11.5px]"
                        >aims.issues.list</code
                    >
                    y al resto de herramientas desde cualquier prompt.
                </p>
            </div>

            <div class="space-y-2 pt-1">
                <div
                    class="flex items-center gap-2 text-[12.5px] text-foreground"
                >
                    <span
                        class="flex size-5 items-center justify-center rounded-full bg-muted text-[11px] font-semibold text-foreground"
                        >B</span
                    >
                    <span
                        >O súbelo al repositorio con
                        <code
                            class="rounded bg-muted px-1 py-0.5 font-mono text-[11.5px]"
                            >.mcp.json</code
                        ></span
                    >
                </div>
                <p class="text-[12px] text-muted-foreground">
                    Colócalo en la raíz del proyecto. Quien clone el repositorio
                    y ejecute Claude Code tendrá que autorizar el acceso.
                </p>
                <div class="relative">
                    <pre
                        class="overflow-x-auto rounded-md border border-border bg-muted/30 px-3 py-2.5 font-mono text-[12px] leading-snug text-foreground"
                        >{{ claudeCodeConfig }}</pre
                    >
                    <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        class="absolute top-1.5 right-1.5 h-7 gap-1 text-[12px]"
                        @click="copy(claudeCodeConfig, 'configuración')"
                    >
                        <Copy class="size-3.5" />
                        Copiar
                    </Button>
                </div>
            </div>
        </section>

        <!-- Tools preview -->
        <section class="space-y-2">
            <h3 class="text-[13px] font-medium text-foreground">
                Herramientas disponibles
            </h3>
            <p class="text-[12.5px] text-muted-foreground">
                Todo lo que puedes hacer desde la interfaz, Claude puede hacerlo
                mediante MCP. Limitado a tu espacio de trabajo activo.
            </p>
            <ul
                class="grid grid-cols-1 gap-1 text-[12.5px] text-muted-foreground sm:grid-cols-2"
            >
                <li>· workspace.current</li>
                <li>· workspace.search</li>
                <li>· issues.list / get / create / update</li>
                <li>· issues.transition / archive / delete / comment</li>
                <li>· projects.list / get / create / update</li>
                <li>· projects.add_milestone</li>
                <li>· cycles.list / get / create</li>
                <li>· initiatives.list / create</li>
                <li>· views.list</li>
                <li>· inbox.list</li>
            </ul>
        </section>

        <!-- Tokens (placeholder) -->
        <section v-if="mcp.tokens?.length" class="space-y-2">
            <h3 class="text-[13px] font-medium text-foreground">
                Tokens de acceso personal
            </h3>
            <ul class="divide-y divide-border rounded-md border border-border">
                <li
                    v-for="t in mcp.tokens"
                    :key="t.id"
                    class="flex items-center justify-between gap-3 px-3 py-2 text-[12.5px]"
                >
                    <div>
                        <div class="font-medium text-foreground">
                            {{ t.name }}
                        </div>
                        <div class="text-muted-foreground">
                            Último uso: {{ t.last_used_at ?? 'nunca' }}
                        </div>
                    </div>
                    <span
                        class="rounded-full border border-border bg-card px-2 py-0.5 text-[11px] text-muted-foreground"
                        >{{ t.scopes.join(', ') || 'mcp' }}</span
                    >
                </li>
            </ul>
        </section>

        <div class="space-y-4">
            <Heading
                variant="small"
                title="Tokens personales"
                description="Genera un token para conectar Herdr o cualquier cliente MCP que no pueda usar OAuth."
            />
            <PersonalTokens :key="tokensKey" />
        </div>

        <p class="text-[11.5px] text-muted-foreground">
            <a
                href="https://modelcontextprotocol.io"
                target="_blank"
                rel="noreferrer"
                class="inline-flex items-center gap-1 hover:text-foreground"
            >
                Más información sobre MCP
                <ExternalLink class="size-3" />
            </a>
        </p>
    </div>
</template>
