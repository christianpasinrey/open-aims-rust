<script setup lang="ts">
import { Link } from '@inertiajs/vue3';
import { computed } from 'vue';
import ProgressBar from '@/components/portal/ProgressBar.vue';
import TaskFold from '@/components/portal/TaskFold.vue';
import MarkdownContent from '@/components/repo/MarkdownContent.vue';
import { longDate } from '@/lib/utils';
import type { Story } from './types';

const props = defineProps<{ story: Story }>();

const foldLabel = computed(() => {
    const n = props.story.tasks.length;

    if (props.story.partial_of) {
        return `Incluye ${n} de sus ${props.story.partial_of} tareas`;
    }

    return n === 1 ? '1 tarea' : `${n} tareas`;
});
</script>

<template>
    <article class="px-4 py-4" data-test="story">
        <div class="flex items-start justify-between gap-3">
            <h3 class="min-w-0 text-[15px] leading-snug font-medium">
                <Link
                    v-if="story.identifier"
                    :href="`/portal/tareas/${story.identifier}`"
                    class="hover:underline"
                    >{{ story.title }}</Link
                >
                <template v-else>{{ story.title }}</template>
            </h3>
            <span
                class="shrink-0 pt-0.5 text-[12.5px]"
                :class="
                    story.status === 'Terminada'
                        ? 'text-success'
                        : 'text-muted-foreground'
                "
                >{{ story.status }}</span
            >
        </div>
        <p v-if="story.area" class="mt-0.5 text-[12.5px] text-muted-foreground">
            {{ story.area }}
        </p>
        <div
            v-if="story.summary"
            class="mt-1.5 max-w-[70ch] text-[13.5px] text-muted-foreground"
        >
            <MarkdownContent :source="story.summary" />
        </div>
        <p
            v-if="story.delivery && !story.delivery.done"
            class="mt-1.5 text-[13px]"
        >
            Entrega prevista para el {{ longDate(story.delivery.date) }}
        </p>
        <p v-else-if="story.delivery" class="mt-1.5 text-[13px] text-success">
            Terminado el {{ longDate(story.delivery.date) }}
        </p>
        <ProgressBar
            :progress="story.progress"
            :label="`Progreso de ${story.title}`"
            class="mt-3"
        />
        <TaskFold :tasks="story.tasks" :label="foldLabel" class="mt-1" />
    </article>
</template>
