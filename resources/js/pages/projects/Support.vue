<script setup lang="ts">
import { Head, Link, router, useForm } from '@inertiajs/vue3';
import {
    ArrowLeft,
    Copy,
    KeyRound,
    LifeBuoy,
    ShieldCheck,
} from 'lucide-vue-next';
import { computed } from 'vue';
import { toast } from 'vue-sonner';
import InputError from '@/components/InputError.vue';
import StatusIcon from '@/components/repo/StatusIcon.vue';
import { Button } from '@/components/ui/button';
import { Label } from '@/components/ui/label';
import { relativeTime } from '@/lib/utils';

const props = defineProps<{
    project: { slug: string; name: string };
    teams: Array<{ id: number; name: string; key: string }>;
    widget: {
        public_key: string;
        team_id: number;
        allowed_origins: string[];
        enabled: boolean;
        secret: string | null;
        script_url: string;
    } | null;
    tickets: Array<{
        id: number;
        identifier: string;
        title: string;
        kind: 'incidencia' | 'duda' | 'mejora';
        state: { name: string; type: string; color: string } | null;
        reporter: string | null;
        verified: boolean;
        created_at: string | null;
    }>;
    can_manage: boolean;
}>();

const KIND: Record<string, string> = {
    incidencia: 'Incidencia',
    duda: 'Duda',
    mejora: 'Mejora',
};

const form = useForm({
    team_id: props.widget?.team_id ?? props.teams[0]?.id ?? '',
    allowed_origins: (props.widget?.allowed_origins ?? []).join('\n'),
    enabled: props.widget?.enabled ?? true,
});

const snippet = computed(() =>
    props.widget
        ? `<script src="${props.widget.script_url}"\n data-key="${props.widget.public_key}"\n data-app-version="1.0.0" async><\/script>`
        : '',
);

const signingExample = computed(
    () => `// En TU servidor (nunca en el navegador): firma la identidad del usuario.
$payload = rtrim(strtr(base64_encode(json_encode([
    'email' => $user->email,
    'name' => $user->name,
    'external_id' => (string) $user->id,
    'exp' => time() + 600, // 10 minutos
])), '+/', '-_'), '=');
$sig = rtrim(strtr(base64_encode(hash_hmac('sha256', $payload, AIMS_WIDGET_SECRET, true)), '+/', '-_'), '=');
$identity = $payload.'.'.$sig; // pásalo en data-identity o AimsSupport.identify()`,
);

function save(): void {
    form.post(`/projects/${props.project.slug}/support`, {
        preserveScroll: true,
    });
}

function rotate(): void {
    if (
        confirm(
            'Se generará una clave nueva y la actual dejará de funcionar. ¿Seguir?',
        )
    ) {
        router.post(
            `/projects/${props.project.slug}/support/rotate`,
            {},
            { preserveScroll: true },
        );
    }
}

async function copy(text: string, what: string): Promise<void> {
    await navigator.clipboard.writeText(text);
    toast.success(`${what} copiado`);
}
</script>

<template>
    <Head :title="`Soporte · ${project.name}`" />

    <div class="flex h-full flex-1 flex-col overflow-hidden">
        <header
            class="flex shrink-0 items-center gap-3 border-b border-border px-5 py-3"
        >
            <Link
                :href="`/projects/${project.slug}`"
                class="text-muted-foreground hover:text-foreground"
                :aria-label="`Volver a ${project.name}`"
            >
                <ArrowLeft class="size-4" />
            </Link>
            <LifeBuoy class="size-4 text-muted-foreground" />
            <h1 class="text-[13px] font-medium">{{ project.name }}</h1>
            <span class="text-[13px] text-muted-foreground">· Soporte</span>
        </header>

        <div
            class="grid flex-1 gap-8 overflow-y-auto px-5 py-6 lg:grid-cols-[minmax(0,1fr)_420px]"
        >
            <!-- Tickets -->
            <section>
                <h2 class="mb-3 text-[13px] font-medium">Tickets recibidos</h2>
                <div
                    v-if="!tickets.length"
                    class="rounded-lg border border-dashed border-border p-8 text-center text-[13.5px] text-muted-foreground"
                >
                    Aún no ha llegado ningún ticket. Cuando el widget esté
                    instalado en la app del cliente, aparecerán aquí y en «Por
                    revisar» del equipo.
                </div>
                <ul
                    v-else
                    class="divide-y divide-border rounded-lg border border-border bg-card"
                >
                    <li v-for="t in tickets" :key="t.id">
                        <Link
                            :href="`/issues/${t.identifier}`"
                            class="flex items-center gap-2.5 px-3 py-2 text-[13px] hover:bg-accent"
                        >
                            <StatusIcon
                                :type="t.state?.type"
                                :color="t.state?.color"
                                :title="t.state?.name"
                            />
                            <span
                                class="font-mono text-[12px] text-muted-foreground"
                                >{{ t.identifier }}</span
                            >
                            <span
                                class="rounded bg-muted px-1.5 text-[11px] text-muted-foreground"
                                >{{ KIND[t.kind] }}</span
                            >
                            <span class="truncate">{{ t.title }}</span>
                            <span
                                class="ml-auto flex shrink-0 items-center gap-1 text-[12px] text-muted-foreground"
                            >
                                <ShieldCheck
                                    v-if="t.verified"
                                    class="size-3.5 text-[#3f8f5f]"
                                    aria-label="Identidad verificada"
                                />
                                {{ t.reporter }} ·
                                {{ relativeTime(t.created_at) }}
                            </span>
                        </Link>
                    </li>
                </ul>
            </section>

            <!-- Widget settings -->
            <aside class="flex flex-col gap-6">
                <form
                    class="grid gap-3 rounded-lg border border-border bg-card p-4"
                    @submit.prevent="save"
                >
                    <h2 class="text-[13px] font-medium">Widget de soporte</h2>
                    <p class="text-[12.5px] text-muted-foreground">
                        Un botón «Soporte» dentro de la app del cliente. Cada
                        envío crea una tarea en «Por revisar» con la etiqueta
                        Soporte.
                    </p>
                    <fieldset :disabled="!can_manage" class="grid gap-3">
                        <div class="grid gap-1.5">
                            <Label for="w-team"
                                >Equipo que recibe los tickets</Label
                            >
                            <select
                                id="w-team"
                                v-model="form.team_id"
                                class="rounded-md border border-input px-2 py-1.5 text-sm"
                            >
                                <option
                                    v-for="t in teams"
                                    :key="t.id"
                                    :value="t.id"
                                >
                                    {{ t.name }} ({{ t.key }})
                                </option>
                            </select>
                            <InputError :message="form.errors.team_id" />
                            <p
                                v-if="!teams.length"
                                class="text-[12px] text-destructive"
                            >
                                Asigna antes un equipo a este proyecto.
                            </p>
                        </div>
                        <div class="grid gap-1.5">
                            <Label for="w-origins"
                                >Dominios donde se instalará (uno por
                                línea)</Label
                            >
                            <textarea
                                id="w-origins"
                                v-model="form.allowed_origins"
                                rows="3"
                                placeholder="https://app.cliente.com"
                                class="rounded-md border border-input bg-transparent px-3 py-2 font-mono text-[12.5px]"
                            />
                            <InputError
                                :message="form.errors.allowed_origins"
                            />
                        </div>
                        <label class="flex items-center gap-2 text-[13px]">
                            <input v-model="form.enabled" type="checkbox" />
                            Activo
                        </label>
                        <div class="flex justify-end">
                            <Button
                                type="submit"
                                size="sm"
                                :disabled="form.processing || !teams.length"
                                >{{
                                    widget ? 'Guardar' : 'Activar widget'
                                }}</Button
                            >
                        </div>
                    </fieldset>
                </form>

                <section
                    v-if="widget"
                    class="grid gap-3 rounded-lg border border-border bg-card p-4 text-[12.5px]"
                >
                    <h2 class="text-[13px] font-medium">Instalación</h2>
                    <p class="text-muted-foreground">
                        Pega esto antes de <code>&lt;/body&gt;</code> en la app
                        del cliente:
                    </p>
                    <pre
                        class="overflow-x-auto rounded-md bg-muted p-2 font-mono text-[11.5px]"
                        >{{ snippet }}</pre
                    >
                    <Button
                        size="sm"
                        variant="secondary"
                        class="w-fit"
                        @click="copy(snippet, 'Fragmento')"
                    >
                        <Copy class="size-3.5" /> Copiar fragmento
                    </Button>
                    <p class="text-muted-foreground">
                        Si la app tiene política CSP, añade este dominio de AIMS
                        a <code>script-src</code> y <code>connect-src</code>.
                    </p>

                    <h3
                        class="mt-2 flex items-center gap-1.5 text-[13px] font-medium"
                    >
                        <KeyRound class="size-3.5" /> Identidad firmada
                    </h3>
                    <p class="text-muted-foreground">
                        Si sus usuarios ya han iniciado sesión, el servidor del
                        cliente firma su identidad y el widget no les pide
                        nombre ni email. Solo a ellos les avisaremos por correo
                        de las respuestas.
                    </p>
                    <div
                        v-if="widget.secret"
                        class="rounded-md border border-warning/40 bg-warning/10 p-2"
                    >
                        <p class="mb-1 font-medium">
                            Clave de firma: cópiala ahora, no se volverá a
                            mostrar.
                        </p>
                        <code class="block font-mono text-[11.5px] break-all">{{
                            widget.secret
                        }}</code>
                        <Button
                            size="sm"
                            variant="secondary"
                            class="mt-2"
                            @click="copy(widget.secret, 'Clave')"
                        >
                            <Copy class="size-3.5" /> Copiar clave
                        </Button>
                    </div>
                    <pre
                        class="overflow-x-auto rounded-md bg-muted p-2 font-mono text-[11px]"
                        >{{ signingExample }}</pre
                    >
                    <Button
                        v-if="can_manage"
                        size="sm"
                        variant="ghost"
                        class="w-fit text-muted-foreground"
                        @click="rotate"
                    >
                        Generar una clave nueva
                    </Button>
                </section>
            </aside>
        </div>
    </div>
</template>
