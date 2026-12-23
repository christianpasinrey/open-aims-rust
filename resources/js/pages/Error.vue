<script setup lang="ts">
import { Head, Link } from '@inertiajs/vue3';
import type { VNode } from 'vue';

// The framework renders HTTP errors as this page; a two-argument layout skips the app shell.
defineOptions({
    layout: (_h: unknown, page: VNode) => page,
});

defineProps<{
    error: {
        status: number;
        message: string;
    };
}>();
</script>

<template>
    <Head :title="error.message" />

    <main
        class="flex min-h-svh w-full flex-col items-center justify-center bg-background px-6 text-center text-foreground antialiased"
    >
        <p class="text-[13px] font-medium text-muted-foreground">
            {{ error.status }}
        </p>
        <h1 class="mt-2 text-2xl font-semibold tracking-tight">
            {{ error.message }}
        </h1>
        <Link
            href="/"
            class="mt-6 rounded-md border border-border bg-card px-4 py-2 text-[13px] font-medium text-foreground transition-colors hover:bg-accent"
        >
            Volver al inicio
        </Link>
    </main>
</template>
