<script setup lang="ts">
import { router } from '@inertiajs/vue3';
import { Layers } from 'lucide-vue-next';
import { toast } from 'vue-sonner';

const props = defineProps<{
    identifier: string;
    current: { id?: number; identifier: string; title: string } | null;
    candidates: Array<{ id: number; identifier: string; title: string }>;
}>();

function change(e: Event): void {
    const raw = (e.target as HTMLSelectElement).value;
    const parentId = raw === '' ? null : Number(raw);

    router.patch(
        `/issues/${props.identifier}`,
        { parent_issue_id: parentId },
        {
            preserveScroll: true,
            onError: (errors) =>
                toast.error(
                    errors.parent_issue_id ?? 'No se pudo cambiar la épica.',
                ),
        },
    );
}
</script>

<template>
    <label
        class="flex items-center gap-2 rounded-md px-1 py-1 text-[13px] hover:bg-accent"
    >
        <Layers class="size-3.5 shrink-0 text-muted-foreground" />
        <span class="sr-only">Épica o historia</span>
        <select
            class="min-w-0 flex-1 truncate bg-transparent outline-none"
            :class="current ? 'text-foreground' : 'text-muted-foreground'"
            :value="current?.id ?? ''"
            @change="change"
        >
            <option value="">Sin épica ni historia</option>
            <option
                v-if="current && !candidates.some((c) => c.id === current?.id)"
                :value="current.id"
            >
                {{ current.identifier }} · {{ current.title }}
            </option>
            <option v-for="c in candidates" :key="c.id" :value="c.id">
                {{ c.identifier }} · {{ c.title }}
            </option>
        </select>
    </label>
</template>
