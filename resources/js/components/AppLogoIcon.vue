<script setup lang="ts">
import type { HTMLAttributes } from 'vue';

defineOptions({
    inheritAttrs: false,
});

type Props = {
    className?: HTMLAttributes['class'];
};

defineProps<Props>();
</script>

<template>
    <svg
        xmlns="http://www.w3.org/2000/svg"
        viewBox="0 0 32 32"
        :class="className"
        v-bind="$attrs"
    >
        <path
            fill="currentColor"
            fill-rule="evenodd"
            clip-rule="evenodd"
            d="M9 0h14a9 9 0 0 1 9 9v14a9 9 0 0 1-9 9H9a9 9 0 0 1-9-9V9a9 9 0 0 1 9-9Zm.7 9.3a1.7 1.7 0 0 0 0 3.4h12.6a1.7 1.7 0 0 0 0-3.4H9.7Zm0 5a1.7 1.7 0 0 0 0 3.4h7.6a1.7 1.7 0 0 0 0-3.4H9.7Zm0 5a1.7 1.7 0 0 0 0 3.4h2.6a1.7 1.7 0 0 0 0-3.4H9.7Z"
        />
    </svg>
</template>
