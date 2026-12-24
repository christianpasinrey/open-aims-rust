<script setup lang="ts">
import { Head, Link } from '@inertiajs/vue3';
import { ArrowLeft } from 'lucide-vue-next';
import { computed } from 'vue';
import ProgressBar from '@/components/portal/ProgressBar.vue';
import StoryItem from '@/components/portal/StoryItem.vue';
import TaskFold from '@/components/portal/TaskFold.vue';
import type {
    Group,
    Progress,
    Story,
    TaskSummary,
} from '@/components/portal/types';
import MarkdownContent from '@/components/repo/MarkdownContent.vue';
import { longDate } from '@/lib/utils';

const props = defineProps<{
    project: {
        slug: string;
        name: string;
        description: string | null;
        target_date: string | null;
        progress: Progress;
    };
    areas: Array<Group & { stories: Story[]; tasks: TaskSummary[] }>;
    stories: Story[];
    tasks: TaskSummary[];
}>();

const empty = computed(
    () => !props.areas.length && !props.stories.length && !props.tasks.length,
);
// A project nobody has organised yet: its tasks are all there is to see.
const onlyTasks = computed(() => !props.areas.length && !props.stories.length);

function count(n: number, label: string): string {
    return n === 1 ? `1 ${label}` : `${n} ${label}s`;
}
</script>

<template>
    <Head :title="project.name" />

    <Link
        href="/portal"
        class="inline-flex items-center gap-1 text-[12.5px] text-muted-foreground hover:text-foreground"
    >
        <ArrowLeft class="size-3.5" /> Tus proyectos
    </Link>
    <h1 class="mt-2 text-xl font-semibold">{{ project.name }}</h1>

    <div v-if="project.progress.total" class="mt-4" data-test="progress">
        <ProgressBar
            :progress="project.progress"
            :label="`Progreso de ${project.name}`"
            large
        />
        <p class="mt-1.5 text-[13px] text-muted-foreground">
            {{ project.progress.completed }} de
            {{ count(project.progress.total, 'tarea') }} terminadas<template
                v-if="project.target_date"
                >. Entrega prevista para el
                {{ longDate(project.target_date) }}</template
            >
        </p>
    </div>
    <p
        v-else-if="project.target_date"
        class="mt-1 text-[13.5px] text-muted-foreground"
    >
        Entrega del proyecto prevista para el
        {{ longDate(project.target_date) }}
    </p>
    <div v-if="project.description" class="mt-4 text-[14px]">
        <MarkdownContent :source="project.description" />
    </div>

    <div
        v-if="empty"
        class="mt-8 rounded-lg border border-dashed border-border p-8 text-center text-[13.5px] text-muted-foreground"
    >
        Este proyecto todavía no tiene tareas.
    </div>

    <section
        v-for="area in areas"
        :key="area.identifier"
        class="mt-10"
        data-test="area"
    >
        <div class="flex items-baseline justify-between gap-3">
            <h2 class="text-[17px] font-semibold">
                <Link
                    :href="`/portal/tareas/${area.identifier}`"
                    class="hover:underline"
                    >{{ area.title }}</Link
                >
            </h2>
            <span
                class="shrink-0 text-[13px]"
                :class="
                    area.status === 'Terminada'
                        ? 'text-success'
                        : 'text-muted-foreground'
                "
                >{{ area.status }}</span
            >
        </div>
        <div
            v-if="area.summary"
            class="mt-1 max-w-[70ch] text-[14px] text-muted-foreground"
        >
            <MarkdownContent :source="area.summary" />
        </div>
        <p v-if="area.delivery" class="mt-1 text-[13.5px]">
            {{
                area.delivery.done ? 'Terminado el' : 'Entrega prevista para el'
            }}
            {{ longDate(area.delivery.date) }}
        </p>
        <ProgressBar
            :progress="area.progress"
            :label="`Progreso de ${area.title}`"
            class="mt-2.5"
        />
        <div
            v-if="area.stories.length"
            class="mt-3 divide-y divide-border rounded-lg border border-border bg-card"
        >
            <StoryItem
                v-for="s in area.stories"
                :key="s.identifier"
                :story="s"
            />
        </div>
        <TaskFold
            :tasks="area.tasks"
            :label="count(area.tasks.length, 'tarea') + ' más'"
            class="mt-1"
        />
    </section>

    <section v-if="stories.length" class="mt-8">
        <h2 v-if="areas.length" class="mb-3 text-[17px] font-semibold">
            Además
        </h2>
        <div
            class="divide-y divide-border rounded-lg border border-border bg-card"
        >
            <StoryItem v-for="s in stories" :key="s.identifier" :story="s" />
        </div>
    </section>

    <section v-if="tasks.length" class="mt-6">
        <TaskFold
            :tasks="tasks"
            :label="
                onlyTasks
                    ? count(tasks.length, 'tarea')
                    : `Otras tareas (${tasks.length})`
            "
            :open="onlyTasks"
        />
    </section>
</template>
