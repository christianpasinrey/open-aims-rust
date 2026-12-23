<script setup lang="ts">
import { Head, Link } from '@inertiajs/vue3';
import { computed } from 'vue';
import type { VNode } from 'vue';

// The framework renders HTTP errors as this page; a two-argument layout skips the app shell.
defineOptions({
    layout: (_h: unknown, page: VNode) => page,
});

const props = defineProps<{
    error: {
        status: number;
        message: string;
    };
}>();

// Without a message of its own, an error carries the bare HTTP reason, in English.
const REASONS: Record<string, string> = {
    'Bad Request': 'La petición no es válida',
    Unauthorized: 'Tienes que iniciar sesión',
    Forbidden: 'No tienes permiso para ver esto',
    'Not Found': 'Esta página no existe',
    'Method Not Allowed': 'Esta página no admite esa acción',
    'Request Timeout': 'La petición ha tardado demasiado',
    'Payload Too Large': 'El archivo es demasiado grande',
    'Page Expired': 'La página ha caducado: recárgala',
    'Unprocessable Entity': 'Los datos enviados no son válidos',
    'Too Many Requests': 'Demasiadas peticiones: espera un momento',
    'Internal Server Error': 'Algo ha fallado en el servidor',
    'Service Unavailable': 'AIMS está en mantenimiento',
};
const message = computed(
    () => REASONS[props.error.message] ?? props.error.message,
);
</script>

<template>
    <Head :title="message" />

    <main
        class="flex min-h-svh w-full flex-col items-center justify-center bg-background px-6 text-center text-foreground antialiased"
    >
        <p class="text-[13px] font-medium text-muted-foreground">
            {{ error.status }}
        </p>
        <h1 class="mt-2 text-2xl font-semibold tracking-tight">
            {{ message }}
        </h1>
        <Link
            href="/"
            class="mt-6 rounded-md border border-border bg-card px-4 py-2 text-[13px] font-medium text-foreground transition-colors hover:bg-accent"
        >
            Volver al inicio
        </Link>
    </main>
</template>
