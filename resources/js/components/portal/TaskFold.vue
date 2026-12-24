<script setup lang="ts">
import { Link } from '@inertiajs/vue3';
import { ChevronRight } from 'lucide-vue-next';
import StatusIcon from '@/components/repo/StatusIcon.vue';

// Tasks, folded: title and state only.
defineProps<{
    tasks: Array<{
        identifier?: string;
        title: string;
        state: { name: string; type: string; color: string } | null;
    }>;
    label: string;
    open?: boolean;
}>();
</script>

<template>
    <details v-if="tasks.length" class="group" :open="open">
        <summary
            class="inline-flex min-h-9 cursor-pointer list-none items-center gap-1 rounded-md text-[13px] text-muted-foreground hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring [&::-webkit-details-marker]:hidden"
        >
            <ChevronRight
                class="size-3.5 transition-transform group-open:rotate-90 motion-reduce:transition-none"
            />
            {{ label }}
        </summary>
        <ul class="mt-1 pb-1">
            <li v-for="(t, i) in tasks" :key="t.identifier ?? i">
                <component
                    :is="t.identifier ? Link : 'div'"
                    :href="
                        t.identifier
                            ? `/portal/tareas/${t.identifier}`
                            : undefined
                    "
                    class="flex items-start gap-2.5 rounded-md px-1 py-1.5 text-[13.5px]"
                    :class="{ 'hover:bg-accent': t.identifier }"
                >
                    <StatusIcon
                        :type="t.state?.type"
                        :color="t.state?.color"
                        class="mt-0.5 shrink-0"
                    />
                    <span class="min-w-0 flex-1">{{ t.title }}</span>
                    <span
                        v-if="t.state"
                        class="shrink-0 text-[12.5px] text-muted-foreground"
                        >{{ t.state.name }}</span
                    >
                </component>
            </li>
        </ul>
    </details>
</template>
