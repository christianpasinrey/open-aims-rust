<script setup lang="ts">
import { Head, router } from '@inertiajs/vue3';
import { Waypoints } from 'lucide-vue-next';
import { computed, defineAsyncComponent, onMounted, ref, watch } from 'vue';
import { CONTEXT_LABELS, getJson } from '@/lib/graphs';
import type { MapResponse } from '@/lib/graphs';

const GraphExplorer = defineAsyncComponent(
    () => import('@/components/repo/graphs/GraphExplorer.vue'),
);

const props = defineProps<{
    filters: {
        project: string | null;
        milestone: number | null;
        context: string | null;
    };
    projects: Array<{
        slug: string;
        name: string;
        color: string | null;
        icon: string | null;
    }>;
    contexts: string[];
}>();

const map = ref<MapResponse | null>(null);
const loading = ref(true);
const error = ref<string | null>(null);

let controller: AbortController | null = null;

const query = computed(() => {
    const params = new URLSearchParams();

    if (props.filters.project) {
        params.set('project', props.filters.project);
    }

    if (props.filters.milestone) {
        params.set('milestone', String(props.filters.milestone));
    }

    if (props.filters.context) {
        params.set('context', props.filters.context);
    }

    return params.toString();
});

async function load(): Promise<void> {
    controller?.abort();
    controller = new AbortController();
    loading.value = true;
    error.value = null;

    try {
        map.value = await getJson<MapResponse>(
            `/graphs/map${query.value ? `?${query.value}` : ''}`,
            controller.signal,
        );
    } catch (caught) {
        if (caught instanceof DOMException && caught.name === 'AbortError') {
            return;
        }

        error.value =
            caught instanceof Error
                ? caught.message
                : 'No se pudo cargar el mapa.';
    } finally {
        loading.value = false;
    }
}

function applyFilter(name: 'project' | 'context', value: string): void {
    router.get(
        '/map',
        {
            ...(props.filters.project
                ? { project: props.filters.project }
                : {}),
            ...(props.filters.context
                ? { context: props.filters.context }
                : {}),
            [name]: value || undefined,
        },
        { preserveState: true, preserveScroll: true, replace: true },
    );
}

onMounted(load);

watch(query, load);
</script>

<template>
    <Head title="Mapa" />

    <div class="flex h-full min-h-0 flex-1 flex-col overflow-hidden">
        <header
            class="flex shrink-0 flex-wrap items-center justify-between gap-3 border-b border-border px-4 py-2.5"
        >
            <h1
                class="inline-flex items-center gap-2 text-[13px] text-foreground"
            >
                <Waypoints class="size-4 text-muted-foreground" />
                Mapa
                <span
                    v-if="map"
                    class="text-[12px] text-muted-foreground tabular-nums"
                >
                    {{ map.stats.graphs }}
                    {{ map.stats.graphs === 1 ? 'grafo' : 'grafos' }} ·
                    {{ map.stats.nodes }}
                    {{ map.stats.nodes === 1 ? 'nodo' : 'nodos' }}
                </span>
            </h1>

            <div class="flex flex-wrap items-center gap-2">
                <label class="sr-only" for="map-project">Proyecto</label>
                <select
                    id="map-project"
                    :value="filters.project ?? ''"
                    class="h-8 rounded-md border border-input bg-background px-2 text-[12.5px] text-foreground"
                    @change="
                        applyFilter(
                            'project',
                            ($event.target as HTMLSelectElement).value,
                        )
                    "
                >
                    <option value="">Todos los proyectos</option>
                    <option
                        v-for="project in projects"
                        :key="project.slug"
                        :value="project.slug"
                    >
                        {{ project.name }}
                    </option>
                </select>

                <label class="sr-only" for="map-context">Contexto</label>
                <select
                    id="map-context"
                    :value="filters.context ?? ''"
                    class="h-8 rounded-md border border-input bg-background px-2 text-[12.5px] text-foreground"
                    @change="
                        applyFilter(
                            'context',
                            ($event.target as HTMLSelectElement).value,
                        )
                    "
                >
                    <option value="">Todos los contextos</option>
                    <option
                        v-for="context in contexts"
                        :key="context"
                        :value="context"
                    >
                        {{ CONTEXT_LABELS[context] ?? context }}
                    </option>
                </select>
            </div>
        </header>

        <main class="flex min-h-0 flex-1 flex-col px-4 py-3">
            <p
                v-if="loading && !map"
                class="text-[12.5px] text-muted-foreground"
            >
                Cargando el mapa…
            </p>

            <p v-else-if="error" class="text-[12.5px] text-rose-400">
                No se pudo cargar el mapa ({{ error }}).
            </p>

            <div
                v-else-if="map && map.stats.graphs === 0"
                class="mx-auto mt-10 max-w-md rounded-md border border-dashed border-border px-6 py-10 text-center text-[13px] text-muted-foreground"
            >
                Aún no hay grafos en esta vista. Cada grafo que Claude adjunta a
                una tarea, hito o proyecto con
                <code class="font-mono text-[12px]">graphs-attach</code> se suma
                a este mapa.
            </div>

            <GraphExplorer
                v-else-if="map"
                :data="map"
                searchable
                class="min-h-0 flex-1"
            />
        </main>
    </div>
</template>
