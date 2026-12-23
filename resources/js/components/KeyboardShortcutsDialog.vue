<script setup lang="ts">
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';

defineProps<{ open: boolean }>();
defineEmits<{ 'update:open': [value: boolean] }>();

type ShortcutGroup = {
    title: string;
    items: Array<{ keys: string[]; label: string }>;
};

const groups: ShortcutGroup[] = [
    {
        title: 'Navegación',
        items: [
            { keys: ['G', 'I'], label: 'Ir a tareas' },
            { keys: ['G', 'P'], label: 'Ir a proyectos' },
            { keys: ['G', 'C'], label: 'Ir a sprints' },
            { keys: ['G', 'H'], label: 'Ir al inicio' },
        ],
    },
    {
        title: 'Acciones',
        items: [
            { keys: ['C'], label: 'Crear tarea' },
            { keys: ['Ctrl', 'K'], label: 'Abrir la búsqueda' },
            { keys: ['?'], label: 'Ver atajos de teclado' },
        ],
    },
];
</script>

<template>
    <Dialog :open="open" @update:open="$emit('update:open', $event)">
        <DialogContent class="sm:max-w-md">
            <DialogHeader>
                <DialogTitle>Atajos de teclado</DialogTitle>
                <DialogDescription>
                    Muévete más rápido por el espacio de trabajo.
                </DialogDescription>
            </DialogHeader>

            <div class="space-y-5">
                <section v-for="group in groups" :key="group.title">
                    <h3
                        class="mb-2 text-[11px] font-medium tracking-wide text-muted-foreground uppercase"
                    >
                        {{ group.title }}
                    </h3>
                    <ul class="space-y-1.5">
                        <li
                            v-for="item in group.items"
                            :key="item.label"
                            class="flex items-center justify-between text-[13px]"
                        >
                            <span class="text-foreground">{{
                                item.label
                            }}</span>
                            <span class="flex items-center gap-1">
                                <kbd
                                    v-for="(k, idx) in item.keys"
                                    :key="idx"
                                    class="inline-flex min-w-[1.4rem] items-center justify-center rounded border border-border bg-card px-1.5 py-0.5 text-[11px] font-medium text-muted-foreground"
                                >
                                    {{ k }}
                                </kbd>
                            </span>
                        </li>
                    </ul>
                </section>
            </div>
        </DialogContent>
    </Dialog>
</template>
