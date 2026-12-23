<script setup lang="ts">
import { computed } from 'vue';

type Type =
    | 'triage'
    | 'backlog'
    | 'unstarted'
    | 'started'
    | 'completed'
    | 'canceled';

const props = withDefaults(
    defineProps<{
        type?: Type | string | null;
        color?: string | null;
        progress?: number;
        size?: number;
        title?: string;
    }>(),
    { type: 'unstarted', size: 14 },
);

const t = computed<Type>(() => {
    const v = (props.type ?? 'unstarted') as Type;

    return [
        'triage',
        'backlog',
        'unstarted',
        'started',
        'completed',
        'canceled',
    ].includes(v as string)
        ? v
        : 'unstarted';
});

const fallbackColor = computed<string>(() => {
    switch (t.value) {
        case 'triage':
            return '#e09a1a';
        case 'started':
            return '#d97706';
        case 'completed':
            return '#3f8f5f';
        default:
            return '#a8a29e';
    }
});

const stroke = computed<string>(() => props.color ?? fallbackColor.value);
const fill = computed<string>(() => props.color ?? fallbackColor.value);

// Started: the tile fills from the bottom like a glass, by progress
// (default ~35%). Inner area spans y=3.5..10.5 (7 units).
const startedProgress = computed<number>(() =>
    typeof props.progress === 'number'
        ? Math.max(0, Math.min(1, props.progress))
        : 0.35,
);
const startedFillHeight = computed<number>(() =>
    Math.max(1.4, 7 * startedProgress.value),
);
</script>

<template>
    <svg
        :width="size"
        :height="size"
        viewBox="0 0 14 14"
        fill="none"
        xmlns="http://www.w3.org/2000/svg"
        aria-hidden="true"
        role="img"
        :title="title"
        class="shrink-0"
    >
        <!-- Sistema propio: baldosas cuadradas redondeadas. -->

        <!-- TRIAGE (por revisar): baldosa discontinua con punto central -->
        <template v-if="t === 'triage'">
            <rect
                x="1.75"
                y="1.75"
                width="10.5"
                height="10.5"
                rx="3"
                :stroke="stroke"
                stroke-width="1.5"
                stroke-dasharray="2.2 1.6"
            />
            <circle cx="7" cy="7" r="1.6" :fill="fill" />
        </template>

        <!-- BACKLOG: baldosa punteada -->
        <template v-else-if="t === 'backlog'">
            <rect
                x="1.75"
                y="1.75"
                width="10.5"
                height="10.5"
                rx="3"
                :stroke="stroke"
                stroke-width="1.5"
                stroke-dasharray="0.1 2.4"
                stroke-linecap="round"
            />
        </template>

        <!-- UNSTARTED (pendiente): baldosa vacía -->
        <template v-else-if="t === 'unstarted'">
            <rect
                x="1.75"
                y="1.75"
                width="10.5"
                height="10.5"
                rx="3"
                :stroke="stroke"
                stroke-width="1.5"
            />
        </template>

        <!-- STARTED (en curso): baldosa que se llena desde abajo -->
        <template v-else-if="t === 'started'">
            <rect
                x="1.75"
                y="1.75"
                width="10.5"
                height="10.5"
                rx="3"
                :stroke="stroke"
                stroke-width="1.5"
            />
            <rect
                x="3.5"
                :y="10.5 - startedFillHeight"
                width="7"
                :height="startedFillHeight"
                rx="1.4"
                :fill="fill"
            />
        </template>

        <!-- COMPLETED (hecho): baldosa rellena con check -->
        <template v-else-if="t === 'completed'">
            <rect x="1" y="1" width="12" height="12" rx="3.5" :fill="fill" />
            <path
                d="M4.3 7.3 L6.1 9 L9.7 5.2"
                stroke="white"
                stroke-width="1.6"
                stroke-linecap="round"
                stroke-linejoin="round"
                fill="none"
            />
        </template>

        <!-- CANCELED (cancelada): baldosa tenue cruzada por una diagonal -->
        <template v-else-if="t === 'canceled'">
            <rect
                x="1.75"
                y="1.75"
                width="10.5"
                height="10.5"
                rx="3"
                :stroke="stroke"
                stroke-width="1.5"
                opacity="0.7"
            />
            <path
                d="M4.4 9.6 L9.6 4.4"
                :stroke="stroke"
                stroke-width="1.6"
                stroke-linecap="round"
            />
        </template>
    </svg>
</template>
