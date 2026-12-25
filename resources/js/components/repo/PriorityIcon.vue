<script setup lang="ts">
import { computed } from 'vue';

const props = withDefaults(
    defineProps<{
        priority?: number;
        size?: number;
        title?: string;
    }>(),
    { priority: 0, size: 14 },
);

const p = computed<number>(() => {
    const v = Number(props.priority ?? 0);

    return [0, 1, 2, 3, 4].includes(v) ? v : 0;
});

// Valores: 1=Urgente, 2=Alta, 3=Media, 4=Baja, 0=Sin prioridad.
// High, medium and low: a row of three dots, lit according to the priority.
const litCount = computed<number>(() => {
    switch (p.value) {
        case 2:
            return 3;
        case 3:
            return 2;
        case 4:
            return 1;
        default:
            return 0;
    }
});

const accent = computed<string>(() => {
    switch (p.value) {
        case 2:
            return '#e0702b';
        case 3:
            return '#d9a227';
        default:
            return '#8a837d';
    }
});

const dots = [2.6, 7, 11.4];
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
        <!-- URGENTE: rombo relleno con exclamación -->
        <template v-if="p === 1">
            <rect
                x="2.2"
                y="2.2"
                width="9.6"
                height="9.6"
                rx="2.2"
                transform="rotate(45 7 7)"
                fill="#d93f2b"
            />
            <rect
                x="6.35"
                y="3.6"
                width="1.3"
                height="4.4"
                rx="0.65"
                fill="white"
            />
            <circle cx="7" cy="9.9" r="0.8" fill="white" />
        </template>

        <!-- SIN PRIORIDAD: un guion tenue -->
        <template v-else-if="p === 0">
            <rect
                x="3"
                y="6.3"
                width="8"
                height="1.4"
                rx="0.7"
                fill="#a8a29e"
            />
        </template>

        <!-- ALTA / MEDIA / BAJA: tres puntos, encendidos de izquierda a derecha -->
        <template v-else>
            <circle
                v-for="(cx, i) in dots"
                :key="cx"
                :cx="cx"
                cy="7"
                r="1.8"
                :fill="i < litCount ? accent : '#a8a29e'"
                :opacity="i < litCount ? 1 : 0.35"
            />
        </template>
    </svg>
</template>
