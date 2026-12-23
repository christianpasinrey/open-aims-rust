<script setup lang="ts">
import { Link, router } from '@inertiajs/vue3';
import { GripVertical } from 'lucide-vue-next';
import { computed } from 'vue';
import { toast } from 'vue-sonner';
import PriorityIcon from '@/components/repo/PriorityIcon.vue';
import StatusIcon from '@/components/repo/StatusIcon.vue';
import type { BacklogIssue, BacklogSprint } from './backlog';

const props = defineProps<{ row: BacklogIssue; sprints: BacklogSprint[] }>();

// A task only goes into a sprint of its own team.
const options = computed(() =>
    props.sprints.filter((s) => s.team_id === props.row.team_id),
);
// Its sprint may be over without being closed: still shown as the current one.
const past = computed(() =>
    options.value.some((s) => s.id === props.row.cycle?.id)
        ? null
        : props.row.cycle,
);

function setSprint(e: Event): void {
    const select = e.target as HTMLSelectElement;
    router.patch(
        `/issues/${props.row.identifier}`,
        { cycle_id: select.value === '' ? null : Number(select.value) },
        {
            preserveScroll: true,
            onError: (errors) => {
                toast.error(errors.cycle_id ?? 'No se pudo mover al sprint.');
                select.value = String(props.row.cycle?.id ?? '');
            },
        },
    );
}
</script>

<template>
    <GripVertical class="size-3.5 cursor-grab text-muted-foreground" />
    <PriorityIcon :priority="row.priority" class="hidden sm:block" />
    <StatusIcon
        :type="row.state?.type"
        :color="row.state?.color"
        :title="row.state?.name"
    />
    <Link
        :href="`/issues/${row.identifier}`"
        class="shrink-0 font-mono text-[12px] whitespace-nowrap text-muted-foreground hover:underline"
        >{{ row.identifier }}</Link
    >
    <span class="min-w-0 flex-1 truncate">{{ row.title }}</span>
    <span
        v-if="row.estimate"
        class="hidden shrink-0 text-[12px] whitespace-nowrap text-muted-foreground tabular-nums sm:inline"
        >{{ row.estimate }} pts</span
    >
    <select
        class="max-w-32 shrink-0 rounded border border-input bg-transparent px-1.5 py-0.5 text-[12px]"
        :value="row.cycle?.id ?? ''"
        :aria-label="`Sprint de ${row.identifier}`"
        @change="setSprint"
    >
        <option value="">Backlog</option>
        <option v-if="past" :value="past.id">{{ past.name }}</option>
        <option v-for="s in options" :key="s.id" :value="s.id">
            {{ s.name }}
        </option>
    </select>
</template>
