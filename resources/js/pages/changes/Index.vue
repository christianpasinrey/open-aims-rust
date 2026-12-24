<script setup lang="ts">
import { Head, Link, router } from '@inertiajs/vue3';
import {
    FlaskConicalOff,
    GitPullRequest,
    Github,
    TriangleAlert,
    Waypoints,
} from 'lucide-vue-next';
import { computed } from 'vue';
import { safeHref } from '@/lib/safeHref';

type IssueRef = { identifier: string; title: string };
type PrRef = {
    number: number;
    title: string;
    url: string | null;
    issues: IssueRef[];
};
type ModuleRow = {
    module: string;
    prs: number;
    open: number;
    files: number;
    lines: number;
    test_share: number;
    untested_prs: number;
    issues: IssueRef[];
    last: string | null;
};

const props = defineProps<{
    map: {
        days: number;
        status: { connected: boolean; repos: number };
        prs: { total: number; open: number; pending: number };
        collisions: { a: PrRef; b: PrRef; files: string[]; count: number }[];
        modules: ModuleRow[];
        synced_at: string | null;
    };
    app_configured: boolean;
    is_admin: boolean;
    has_graphs: boolean;
}>();

const maxLines = computed(() =>
    Math.max(1, ...props.map.modules.map((m) => m.lines)),
);

function setDays(days: number) {
    router.get(
        '/changes',
        { days },
        { preserveScroll: true, preserveState: true },
    );
}

function ago(iso: string | null): string {
    if (!iso) {
        return '—';
    }

    const h = Math.floor((Date.now() - new Date(iso).getTime()) / 3600000);

    if (h < 1) {
        return 'hace un rato';
    }

    return h < 48 ? `hace ${h} h` : `hace ${Math.floor(h / 24)} d`;
}
</script>

<template>
    <Head title="Mapa de cambios" />

    <div class="flex h-full flex-1 flex-col overflow-hidden">
        <header
            class="flex shrink-0 flex-wrap items-center gap-3 border-b border-border px-5 py-3"
        >
            <Waypoints class="size-4 text-muted-foreground" />
            <h1 class="text-[13px] font-medium">Mapa de cambios</h1>
            <span
                v-if="map.status.connected"
                class="text-[12px] text-muted-foreground"
                >{{ map.prs.total }} PR · {{ map.prs.open }}
                {{ map.prs.open === 1 ? 'abierta' : 'abiertas' }}</span
            >
            <div class="ml-auto flex items-center gap-2">
                <Link
                    v-if="has_graphs"
                    href="/map"
                    class="text-[12.5px] text-muted-foreground hover:text-foreground hover:underline"
                    >Grafos dibujados</Link
                >
                <div
                    v-if="map.status.connected"
                    class="flex rounded-lg border border-border p-0.5 text-[12.5px]"
                >
                    <button
                        v-for="d in [7, 30, 90]"
                        :key="d"
                        type="button"
                        class="min-h-8 rounded-md px-2.5"
                        :class="
                            map.days === d
                                ? 'bg-muted font-medium'
                                : 'text-muted-foreground'
                        "
                        @click="setDays(d)"
                    >
                        {{ d }} días
                    </button>
                </div>
            </div>
        </header>

        <div class="flex-1 overflow-y-auto">
            <div class="mx-auto w-full max-w-6xl space-y-8 px-4 py-6 md:px-6">
                <!-- Not connected: say exactly what to do -->
                <section
                    v-if="!map.status.connected"
                    class="mx-auto max-w-2xl rounded-xl border border-dashed border-border p-6"
                    data-test="changes-not-connected"
                >
                    <div
                        class="flex items-center gap-2 text-[15px] font-medium"
                    >
                        <Github class="size-5" /> Conecta GitHub para ver el
                        mapa
                    </div>
                    <p class="mt-2 text-[13.5px] text-muted-foreground">
                        El mapa se construye solo con lo que toca cada pull
                        request: qué módulos cambia una entrega, si toca tests y
                        qué ramas abiertas chocan entre sí. Nadie tiene que
                        dibujar nada, pero necesita GitHub.
                    </p>
                    <ol class="mt-4 list-decimal space-y-2 pl-5 text-[13.5px]">
                        <li v-if="!app_configured">
                            <span class="font-medium"
                                >Configurar la GitHub App en el servidor</span
                            >
                            (una vez, lo hace quien administra AIMS): crear la
                            App en GitHub con permisos de lectura de
                            <em>Pull requests</em> y <em>Contents</em>, el
                            webhook apuntando a
                            <code class="font-mono text-[12px]"
                                >/gh/webhook</code
                            >
                            y rellenar las variables
                            <code class="font-mono text-[12px]"
                                >GITHUB_APP_*</code
                            >.
                        </li>
                        <li>
                            <span class="font-medium"
                                >Instalarla en este espacio de trabajo</span
                            >
                            desde
                            <Link
                                href="/workspace/github"
                                class="text-brand hover:underline"
                                >Ajustes del espacio → GitHub</Link
                            >, eligiendo los repositorios.
                        </li>
                        <li>
                            <span class="font-medium"
                                >Nombrar las ramas con la tarea</span
                            >, por ejemplo
                            <code class="font-mono text-[12px]"
                                >lam-12-agenda</code
                            >: así cada PR se enlaza sola a su tarea.
                        </li>
                        <li>
                            Para traer el último mes:
                            <code class="font-mono text-[12px]"
                                >open-aims-rust changes:backfill</code
                            >. Después se mantiene solo con cada PR.
                        </li>
                    </ol>
                </section>

                <!-- Connected, nothing yet -->
                <section
                    v-else-if="map.prs.total === 0"
                    class="mx-auto max-w-2xl rounded-xl border border-dashed border-border p-6 text-[13.5px] text-muted-foreground"
                >
                    <p class="text-[15px] font-medium text-foreground">
                        GitHub conectado ({{ map.status.repos }} repos), sin PR
                        en los últimos {{ map.days }} días.
                    </p>
                    <p class="mt-2">
                        Aparecerán aquí en cuanto alguien abra una pull request
                        cuya rama lleve el identificador de la tarea (por
                        ejemplo <code class="font-mono">lam-12-…</code>). Para
                        traer las anteriores:
                        <code class="font-mono"
                            >open-aims-rust changes:backfill</code
                        >.
                    </p>
                </section>

                <template v-else>
                    <p
                        v-if="map.prs.pending"
                        class="text-[12.5px] text-muted-foreground"
                    >
                        Leyendo los ficheros de {{ map.prs.pending }} PR…
                    </p>

                    <!-- Collisions first: that is what needs a decision -->
                    <section class="space-y-2">
                        <h2
                            class="flex items-center gap-2 text-[13px] font-medium"
                            :class="map.collisions.length ? 'text-brand' : ''"
                        >
                            <TriangleAlert class="size-4" />
                            {{
                                map.collisions.length
                                    ? `${map.collisions.length} ${map.collisions.length === 1 ? 'choque' : 'choques'} entre ramas abiertas`
                                    : 'Sin choques entre ramas abiertas'
                            }}
                        </h2>
                        <article
                            v-for="(c, i) in map.collisions"
                            :key="i"
                            class="rounded-xl border border-brand/40 p-3"
                        >
                            <div class="grid gap-2 text-[13px] md:grid-cols-2">
                                <div
                                    v-for="side in [c.a, c.b]"
                                    :key="side.number"
                                >
                                    <a
                                        :href="safeHref(side.url)"
                                        target="_blank"
                                        rel="noopener noreferrer"
                                        class="flex items-center gap-1.5 font-medium hover:underline"
                                    >
                                        <GitPullRequest class="size-3.5" /> #{{
                                            side.number
                                        }}
                                        <span class="truncate">{{
                                            side.title
                                        }}</span>
                                    </a>
                                    <Link
                                        v-for="iss in side.issues"
                                        :key="iss.identifier"
                                        :href="`/issues/${iss.identifier}`"
                                        class="block truncate text-[12px] text-muted-foreground hover:underline"
                                        >{{ iss.identifier }} ·
                                        {{ iss.title }}</Link
                                    >
                                </div>
                            </div>
                            <div class="mt-2 text-[12px] text-muted-foreground">
                                Tocan {{ c.count }}
                                {{ c.count === 1 ? 'fichero' : 'ficheros' }} a
                                la vez:
                                <code
                                    v-for="f in c.files"
                                    :key="f"
                                    class="mr-1.5 font-mono text-[11.5px] break-all text-foreground"
                                    >{{ f }}</code
                                >
                            </div>
                        </article>
                    </section>

                    <!-- Activity by module -->
                    <section class="space-y-2">
                        <h2 class="text-[13px] font-medium">
                            Dónde se mueve el código · últimos
                            {{ map.days }} días
                        </h2>
                        <div class="grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
                            <article
                                v-for="m in map.modules"
                                :key="m.module"
                                class="relative overflow-hidden rounded-xl border border-border p-3"
                                :data-test="`module-${m.module}`"
                            >
                                <div
                                    class="absolute inset-y-0 left-0 bg-brand/10"
                                    :style="{
                                        width: `${(m.lines / maxLines) * 100}%`,
                                    }"
                                />
                                <div class="relative">
                                    <div
                                        class="flex items-center gap-2 text-[14px] font-medium"
                                    >
                                        <span class="truncate font-mono">{{
                                            m.module
                                        }}</span>
                                        <span
                                            v-if="m.open"
                                            class="rounded bg-warning/15 px-1.5 text-[11px] text-warning"
                                            >{{ m.open }}
                                            {{
                                                m.open === 1
                                                    ? 'abierta'
                                                    : 'abiertas'
                                            }}</span
                                        >
                                    </div>
                                    <div
                                        class="mt-0.5 text-[12px] text-muted-foreground"
                                    >
                                        {{ m.prs }} PR · {{ m.files }}
                                        {{
                                            m.files === 1
                                                ? 'fichero'
                                                : 'ficheros'
                                        }}
                                        · {{ m.lines }}
                                        {{
                                            m.lines === 1 ? 'línea' : 'líneas'
                                        }}
                                        · {{ m.test_share }}% tests ·
                                        {{ ago(m.last) }}
                                    </div>
                                    <div
                                        v-if="m.untested_prs"
                                        class="mt-1 flex items-center gap-1 text-[12px] text-destructive"
                                    >
                                        <FlaskConicalOff class="size-3.5" />
                                        {{ m.untested_prs }} PR sin ningún test
                                    </div>
                                    <div class="mt-2 flex flex-wrap gap-1">
                                        <Link
                                            v-for="iss in m.issues"
                                            :key="iss.identifier"
                                            :href="`/issues/${iss.identifier}`"
                                            :title="iss.title"
                                            class="rounded-full border border-border bg-background px-2 py-0.5 font-mono text-[11px] hover:bg-accent"
                                            >{{ iss.identifier }}</Link
                                        >
                                    </div>
                                </div>
                            </article>
                        </div>
                    </section>

                    <p class="text-[12px] text-muted-foreground">
                        Actualizado {{ ago(map.synced_at) }} · se mantiene solo
                        con cada PR de GitHub.
                    </p>
                </template>
            </div>
        </div>
    </div>
</template>
