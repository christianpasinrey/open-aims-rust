<script setup lang="ts">
import { Check, Copy, KeyRound } from 'lucide-vue-next';
import { computed, ref, watch } from 'vue';
import { toast } from 'vue-sonner';
import { confirmPasswordFirst } from '@/lib/confirmPassword';
import { Button } from '@/components/ui/button';
import { store } from '@/routes/settings/developer/tokens';

const props = defineProps<{ endpoint: string }>();

const emit = defineEmits<{ tokenCreated: [] }>();

type AssistantId = 'claude' | 'chatgpt' | 'grok' | 'other';

type Assistant = {
    id: AssistantId;
    label: string;
    // Shown in the button and used to name the personal token.
    who: string;
    // OAuth clients discover /.well-known and register themselves; the rest
    // get a personal bearer token, which goes in the MCP server's settings and
    // never in the prompt: a prompt ends up in chat history.
    oauth: boolean;
    steps: string[];
    promptHint: string;
};

const assistants: Assistant[] = [
    {
        id: 'claude',
        who: 'Claude',
        label: 'Claude',
        oauth: true,
        steps: [
            'En Claude (web o Desktop), ve a Ajustes → Conectores → «Añadir conector personalizado».',
            'Pega la URL del conector. Claude encuentra solo el inicio de sesión (OAuth).',
            'Aprueba el acceso en la pantalla de AIMS que se abre.',
        ],
        promptHint:
            'Pega estas instrucciones en las instrucciones de un proyecto de Claude, o al empezar la conversación.',
    },
    {
        id: 'chatgpt',
        who: 'ChatGPT',
        label: 'ChatGPT',
        oauth: true,
        steps: [
            'En ChatGPT, ve a Ajustes → Aplicaciones y conectores → Avanzado y activa el modo desarrollador.',
            'Crea un conector nuevo: nombre «AIMS», pega la URL del conector y elige autenticación OAuth.',
            'Aprueba el acceso en la pantalla de AIMS que se abre.',
        ],
        promptHint:
            'Pega estas instrucciones en las instrucciones personalizadas, en un proyecto o al empezar la conversación.',
    },
    {
        id: 'grok',
        who: 'Grok',
        label: 'Grok',
        oauth: false,
        steps: [
            'Genera abajo un token para este asistente.',
            'Configura en el bot un servidor MCP remoto (HTTP) con la URL y la cabecera Authorization. El token va solo ahí, nunca en el chat.',
            'Copia el prompt y pégaselo al bot.',
            'Si el bot deja de usarse o se compromete, revoca su token en «Tokens personales».',
        ],
        promptHint:
            'Pégalo en las instrucciones del bot: explica cómo trabajar con AIMS. No lleva el token.',
    },
    {
        id: 'other',
        who: 'el asistente',
        label: 'Otro (token)',
        oauth: false,
        steps: [
            'Genera abajo un token para este asistente.',
            'Configura un servidor MCP remoto (HTTP) con la URL y la cabecera Authorization. El token va solo ahí, nunca en el chat.',
            'Si deja de usarse, revoca su token en «Tokens personales».',
        ],
        promptHint:
            'Pégalo en las instrucciones del asistente: explica cómo trabajar con AIMS. No lleva el token.',
    },
];

const selectedId = ref<AssistantId>('claude');
const selected = computed(
    () => assistants.find((a) => a.id === selectedId.value) ?? assistants[0],
);

// Held in memory only, like PersonalTokens: the server never returns the
// secret again and a reload drops it.
const token = ref<string | null>(null);
const generating = ref(false);
const copied = ref(false);

watch(selectedId, () => {
    token.value = null;
    copied.value = false;
});

function csrfToken(): string {
    return (
        (
            document.querySelector(
                'meta[name="csrf-token"]',
            ) as HTMLMetaElement | null
        )?.content ?? ''
    );
}

async function generateToken() {
    if (generating.value) {
        return;
    }

    generating.value = true;

    try {
        const res = await fetch(store().url, {
            method: 'POST',
            credentials: 'same-origin',
            headers: {
                'Content-Type': 'application/json',
                Accept: 'application/json',
                'X-Requested-With': 'XMLHttpRequest',
                'X-CSRF-TOKEN': csrfToken(),
            },
            body: JSON.stringify({
                name: `Asistente: ${selected.value.who}`,
            }),
        });

        if (res.status === 423) {
            confirmPasswordFirst();

            return;
        }

        if (res.status === 429) {
            toast.error(
                'Has generado demasiados tokens. Vuelve a intentarlo en un minuto.',
            );

            return;
        }

        if (!res.ok) {
            throw new Error(String(res.status));
        }

        const json = await res.json();
        token.value = json.token;
        emit('tokenCreated');
    } catch {
        toast.error('No se ha podido generar el token');
    } finally {
        generating.value = false;
    }
}

const usageGuide = `Cómo trabajar con AIMS
- Antes de crear o cambiar nada, llama a la herramienta \`current\` para saber en qué espacio de trabajo estás.
- Las tareas se llaman CLAVE-N (por ejemplo DEV-42). Si no sabes la clave, pasa \`query\` con palabras del título. Si hay varias coincidencias, pregúntame cuál; no elijas tú.
- Los sprints se identifican por equipo y número. Si no digo cuál, usa el sprint actual.
- Para empezar una tarea usa \`issues-start\`; para cambiarla de estado, \`issues-transition\`.
- Antes de borrar algo pídeme confirmación siempre (\`issues-delete\` la exige).
- Respóndeme en español y de forma breve.`;

const prompt = computed(() => {
    const a = selected.value;

    const connection = a.oauth
        ? `Conexión
- Servidor MCP de AIMS (HTTP): ${props.endpoint}
- Autenticación: OAuth; ya está autorizado como conector.`
        : `Conexión
- Servidor MCP remoto (transporte HTTP «streamable»): ${props.endpoint}
- Etiqueta del servidor: aims
- Autenticación: ya está en la configuración del servidor. Si falla, dímelo; no me pidas el token por aquí.`;

    return `Tienes acceso a AIMS, mi gestor de proyectos (tareas, sprints y proyectos), mediante MCP (Model Context Protocol).

${connection}

${usageGuide}`;
});

const authorization = computed(() =>
    token.value ? `Bearer ${token.value}` : null,
);

function copy(text: string, done: string, onCopied?: () => void) {
    if (!navigator.clipboard) {
        toast.error('El portapapeles no está disponible');

        return;
    }

    navigator.clipboard
        .writeText(text)
        .then(() => {
            onCopied?.();
            toast.success(done);
        })
        .catch(() => toast.error('No se ha podido copiar'));
}

function copyPrompt() {
    copy(prompt.value, 'Prompt copiado', () => {
        copied.value = true;
        setTimeout(() => (copied.value = false), 1500);
    });
}
</script>

<template>
    <section
        class="space-y-4 rounded-md border border-border bg-card p-5"
        data-test="connect-assistant"
    >
        <div class="flex flex-wrap gap-1.5" role="tablist">
            <button
                v-for="a in assistants"
                :key="a.id"
                type="button"
                role="tab"
                :aria-selected="selectedId === a.id"
                class="rounded-full border px-3 py-1 text-[12.5px] transition-colors"
                :class="
                    selectedId === a.id
                        ? 'border-brand bg-brand text-brand-foreground'
                        : 'border-border text-muted-foreground hover:text-foreground'
                "
                :data-test="`connect-assistant-${a.id}`"
                @click="selectedId = a.id"
            >
                {{ a.label }}
            </button>
        </div>

        <div class="space-y-2">
            <div class="text-[12.5px] font-medium text-foreground">
                URL del conector
            </div>
            <div
                class="flex items-center gap-2 rounded-md border border-border bg-muted/30 px-3 py-2 font-mono text-[12.5px]"
            >
                <code class="flex-1 break-all text-foreground">{{
                    endpoint
                }}</code>
                <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    class="h-7 gap-1 text-[12px]"
                    @click="copy(endpoint, 'URL copiada')"
                >
                    <Copy class="size-3.5" />
                    Copiar
                </Button>
            </div>
        </div>

        <ol class="space-y-2 text-[13px] text-muted-foreground">
            <li v-for="(step, i) in selected.steps" :key="i" class="flex gap-3">
                <span
                    class="flex size-5 shrink-0 items-center justify-center rounded-full bg-muted text-[11px] font-semibold text-foreground"
                    >{{ i + 1 }}</span
                >
                <span>{{ step }}</span>
            </li>
        </ol>

        <div v-if="!selected.oauth && !token">
            <Button
                type="button"
                :disabled="generating"
                data-test="connect-assistant-generate"
                @click="generateToken"
            >
                <KeyRound class="size-4" />
                Generar token para {{ selected.who }}
            </Button>
        </div>

        <div v-if="authorization" class="space-y-2">
            <div class="text-[12.5px] font-medium text-foreground">
                Cabecera Authorization
            </div>
            <div
                class="flex items-center gap-2 rounded-md border border-border bg-muted/30 px-3 py-2 font-mono text-[12.5px]"
            >
                <code
                    class="flex-1 break-all text-foreground"
                    data-test="connect-assistant-authorization"
                    >{{ authorization }}</code
                >
                <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    class="h-7 gap-1 text-[12px]"
                    @click="copy(authorization, 'Cabecera copiada')"
                >
                    <Copy class="size-3.5" />
                    Copiar
                </Button>
            </div>
            <p class="text-[12px] text-warning">
                Da acceso a tu cuenta: ponla solo en la configuración del
                servidor MCP, no en el chat. No se volverá a mostrar; si la
                pierdes, revoca el token y genera otro.
            </p>
        </div>

        <div class="space-y-2">
            <div class="flex items-center justify-between gap-2">
                <div class="text-[12.5px] font-medium text-foreground">
                    Prompt para pegar
                </div>
                <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    class="h-7 gap-1 text-[12px]"
                    data-test="connect-assistant-copy"
                    @click="copyPrompt"
                >
                    <Check v-if="copied" class="size-3.5" />
                    <Copy v-else class="size-3.5" />
                    Copiar prompt
                </Button>
            </div>
            <p class="text-[12px] text-muted-foreground">
                {{ selected.promptHint }}
            </p>
            <pre
                class="max-h-80 overflow-auto rounded-md border border-border bg-muted/30 px-3 py-2.5 font-mono text-[12px] leading-snug break-all whitespace-pre-wrap text-foreground"
                data-test="connect-assistant-prompt"
                >{{ prompt }}</pre
            >
        </div>
    </section>
</template>
