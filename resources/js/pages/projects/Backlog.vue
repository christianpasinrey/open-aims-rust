<script setup lang="ts">
import { Head, Link, router } from '@inertiajs/vue3';
import { ArrowLeft, GripVertical, Layers } from 'lucide-vue-next';
import { ref, watch } from 'vue';
import DueDatePicker from '@/components/repo/issues/DueDatePicker.vue';
import type {
    BacklogIssue as Row,
    BacklogSprint,
} from '@/components/repo/projects/backlog';
import BacklogRow from '@/components/repo/projects/BacklogRow.vue';

type Epic = Row & {
    children: Row[];
    area: string | null;
    is_area: boolean;
    client_sees_due_date: boolean;
};

const props = defineProps<{
    project: { id: number; slug: string; name: string; color: string | null };
    epics: Epic[];
    tasks: Row[];
    sprints: BacklogSprint[];
}>();

// Plain-data copy (props are reactive proxies, which structuredClone rejects).
function clone<T>(v: T): T {
    return JSON.parse(JSON.stringify(v)) as T;
}

// Local copies so drag & drop feels instant; the server confirms the order.
const epics = ref<Epic[]>(clone(props.epics));
const tasks = ref<Row[]>(clone(props.tasks));
watch(
    () => [props.epics, props.tasks],
    () => {
        epics.value = clone(props.epics);
        tasks.value = clone(props.tasks);
    },
);

// Drag within one list: épicas, the children of one épica, or loose tasks.
const drag = ref<{ list: Row[]; index: number } | null>(null);

function onDragStart(list: Row[], index: number, e: DragEvent): void {
    drag.value = { list, index };
    e.dataTransfer?.setData('text/plain', String(list[index]!.id));

    if (e.dataTransfer) {
        e.dataTransfer.effectAllowed = 'move';
    }
}

function onDrop(list: Row[], index: number): void {
    const d = drag.value;
    drag.value = null;

    if (!d || d.list !== list || d.index === index) {
        return;
    }

    const [moved] = list.splice(d.index, 1);
    list.splice(index, 0, moved!);
    saveOrder();
}

function saveOrder(): void {
    const ids: number[] = [];

    for (const e of epics.value) {
        ids.push(e.id, ...e.children.map((c) => c.id));
    }

    ids.push(...tasks.value.map((t) => t.id));
    router.put(
        `/projects/${props.project.slug}/backlog/order`,
        { issue_ids: ids },
        { preserveScroll: true, preserveState: true },
    );
}

function isOverdue(row: Row): boolean {
    // Local YYYY-MM-DD, comparable as text.
    return (
        row.due_date !== null &&
        row.due_date < new Date().toLocaleDateString('sv-SE')
    );
}

function points(rows: Row[]): number {
    return rows.reduce((s, r) => s + (r.estimate ?? 0), 0);
}
</script>

<template>
    <Head :title="`Backlog · ${project.name}`" />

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
            <h1 class="text-[13px] font-medium">{{ project.name }}</h1>
            <span class="text-[13px] text-muted-foreground"
                >· Product backlog</span
            >
        </header>

        <div class="flex-1 overflow-y-auto px-5 py-5">
            <p class="mb-4 text-[12.5px] text-muted-foreground">
                Arrastra para priorizar. Asigna cada tarea a un sprint desde
                aquí.
            </p>

            <div
                v-if="!epics.length && !tasks.length"
                class="rounded-lg border border-dashed border-border p-10 text-center text-[13.5px] text-muted-foreground"
            >
                No hay tareas abiertas en este proyecto.
            </div>

            <template v-if="epics.length">
                <section
                    v-for="(epic, ei) in epics"
                    :key="epic.id"
                    class="mb-3 overflow-hidden rounded-lg border border-border bg-card"
                    draggable="true"
                    @dragstart.self="onDragStart(epics, ei, $event)"
                    @dragover.prevent
                    @drop.self="onDrop(epics, ei)"
                >
                    <header
                        class="flex items-center gap-2 border-b border-border bg-muted/40 px-3 py-2"
                        @drop="onDrop(epics, ei)"
                        @dragover.prevent
                    >
                        <GripVertical
                            class="size-3.5 cursor-grab text-muted-foreground"
                        />
                        <Layers class="size-4 text-primary" />
                        <Link
                            :href="`/issues/${epic.identifier}`"
                            class="shrink-0 font-mono text-[12px] whitespace-nowrap text-muted-foreground hover:underline"
                            >{{ epic.identifier }}</Link
                        >
                        <span class="min-w-0 flex-1 text-[13.5px] font-medium"
                            >{{ epic.title }}
                            <span
                                v-if="epic.area"
                                class="block text-[12px] font-normal text-muted-foreground"
                                >En {{ epic.area }}</span
                            ></span
                        >
                        <div class="shrink-0">
                            <DueDatePicker
                                :identifier="epic.identifier"
                                :current="epic.due_date"
                                :overdue="isOverdue(epic)"
                                :client-sees="epic.client_sees_due_date"
                            />
                        </div>
                        <span
                            v-if="epic.children.length || !epic.is_area"
                            class="hidden shrink-0 text-[12px] whitespace-nowrap text-muted-foreground sm:inline"
                            >{{ epic.children.length }} tareas ·
                            {{ points(epic.children) }} pts</span
                        >
                    </header>
                    <ul>
                        <li
                            v-for="(row, ci) in epic.children"
                            :key="row.id"
                            draggable="true"
                            class="flex items-center gap-2.5 px-3 py-1.5 text-[13px] hover:bg-accent"
                            @dragstart.stop="
                                onDragStart(epic.children, ci, $event)
                            "
                            @dragover.prevent
                            @drop.stop="onDrop(epic.children, ci)"
                        >
                            <BacklogRow :row="row" :sprints="sprints" />
                        </li>
                    </ul>
                </section>
            </template>

            <section
                v-if="tasks.length"
                class="overflow-hidden rounded-lg border border-border bg-card"
            >
                <header
                    v-if="epics.length"
                    class="border-b border-border bg-muted/40 px-3 py-2 text-[13px] text-muted-foreground"
                >
                    Tareas sin épica ni historia
                </header>
                <ul>
                    <li
                        v-for="(row, ti) in tasks"
                        :key="row.id"
                        draggable="true"
                        class="flex items-center gap-2.5 px-3 py-1.5 text-[13px] hover:bg-accent"
                        @dragstart="onDragStart(tasks, ti, $event)"
                        @dragover.prevent
                        @drop="onDrop(tasks, ti)"
                    >
                        <BacklogRow :row="row" :sprints="sprints" />
                    </li>
                </ul>
            </section>
        </div>
    </div>
</template>
