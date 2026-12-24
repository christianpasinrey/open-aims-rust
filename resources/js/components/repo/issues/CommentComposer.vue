<script setup lang="ts">
import { useForm } from '@inertiajs/vue3';
import { Eye, EyeOff } from 'lucide-vue-next';

const props = defineProps<{
    identifier: string;
    /** The issue's project belongs to a client: offer the visibility toggle. */
    hasClient: boolean;
}>();

const form = useForm<{ body: string; visibility: 'internal' | 'client' }>({
    body: '',
    visibility: 'internal',
});

function submit(): void {
    if (form.body.trim() === '') {
        return;
    }

    form.post(`/issues/${props.identifier}/comments`, {
        preserveScroll: true,
        onSuccess: () => form.reset('body'),
    });
}

function onKeydown(e: KeyboardEvent): void {
    if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
        e.preventDefault();
        submit();
    }
}
</script>

<template>
    <form
        class="mt-3 rounded-md border border-border bg-card focus-within:ring-2 focus-within:ring-ring/30"
        @submit.prevent="submit"
    >
        <label :for="`comment-${identifier}`" class="sr-only"
            >Nuevo comentario</label
        >
        <textarea
            :id="`comment-${identifier}`"
            v-model="form.body"
            rows="2"
            placeholder="Escribe un comentario… (Ctrl+Enter para enviar)"
            class="block w-full resize-y bg-transparent px-3 py-2 text-[13.5px] outline-none"
            @keydown="onKeydown"
        />
        <div class="flex items-center gap-2 border-t border-border px-2 py-1.5">
            <button
                v-if="hasClient"
                type="button"
                class="inline-flex items-center gap-1.5 rounded px-2 py-1 text-[12px] transition-colors"
                :class="
                    form.visibility === 'client'
                        ? 'bg-primary/10 text-primary'
                        : 'text-muted-foreground hover:text-foreground'
                "
                :aria-pressed="form.visibility === 'client'"
                @click="
                    form.visibility =
                        form.visibility === 'client' ? 'internal' : 'client'
                "
            >
                <Eye v-if="form.visibility === 'client'" class="size-3.5" />
                <EyeOff v-else class="size-3.5" />
                {{
                    form.visibility === 'client'
                        ? 'Visible para el cliente'
                        : 'Interno'
                }}
            </button>
            <span
                v-if="form.errors.body"
                class="text-[12px] text-destructive"
                >{{ form.errors.body }}</span
            >
            <button
                type="submit"
                class="ml-auto rounded-md bg-primary px-2.5 py-1 text-[12.5px] font-medium text-primary-foreground transition-colors hover:bg-primary/90 disabled:opacity-50"
                :disabled="form.processing || form.body.trim() === ''"
            >
                Comentar
            </button>
        </div>
    </form>
</template>
