<script setup lang="ts">
// How far something is, from its tasks (WorkTree::progress).
defineProps<{
    progress: { total: number; completed: number; percent: number };
    label: string;
    large?: boolean;
}>();
</script>

<template>
    <div class="flex items-center gap-3">
        <div
            class="min-w-0 flex-1 overflow-hidden rounded-full bg-muted"
            :class="large ? 'h-2.5' : 'h-1.5'"
            role="progressbar"
            aria-valuemin="0"
            aria-valuemax="100"
            :aria-valuenow="progress.percent"
            :aria-label="label"
        >
            <div
                class="h-full rounded-full"
                :class="progress.percent === 100 ? 'bg-success' : 'bg-primary'"
                :style="{ width: `${progress.percent}%` }"
            />
        </div>
        <span
            class="shrink-0 text-right tabular-nums"
            :class="
                large
                    ? 'text-[15px] font-semibold'
                    : 'w-10 text-[12.5px] text-muted-foreground'
            "
            >{{ progress.percent }} %</span
        >
    </div>
</template>
