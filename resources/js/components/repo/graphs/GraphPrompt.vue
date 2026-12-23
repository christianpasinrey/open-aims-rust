<script setup lang="ts">
import { Check, Copy } from 'lucide-vue-next';
import { computed, ref } from 'vue';
import { toast } from 'vue-sonner';

/**
 * Empty state of the code graphs: what a graph is, and the exact sentence
 * to give an agent working in the repository so it draws one.
 */
const props = defineProps<{
    // "el proyecto aims-x1", "la tarea LAM-12"…; null = let the reader pick.
    // Identifiers only: a name is someone else's text, and this is an order to an agent.
    target: string | null;
    compact?: boolean;
}>();

const prompt = computed(() => {
    const target =
        props.target ?? 'el proyecto que corresponda (dime cuál si dudas)';
    // "a el proyecto" → "al proyecto"
    const where = target.startsWith('el ')
        ? `l ${target.slice(3)}`
        : ` ${target}`;

    return (
        `Lee la guía aims://guides/graphs y el formato con la herramienta graphs-schema de AIMS. ` +
        `Después recorre el código de este repositorio y adjunta a${where} un grafo de sus módulos ` +
        `con graphs-attach: los módulos, las clases y funciones importantes y cómo se llaman entre sí, ` +
        `con stage=implemented. Resume al final qué has incluido.`
    );
});

const copied = ref(false);

function copy(): void {
    navigator.clipboard
        ?.writeText(prompt.value)
        .then(() => {
            copied.value = true;
            setTimeout(() => (copied.value = false), 1800);
        })
        .catch(() => toast.error('No se ha podido copiar'));
}
</script>

<template>
    <div
        class="rounded-lg border border-dashed border-border text-muted-foreground"
        :class="compact ? 'px-3 py-4 text-[12.5px]' : 'px-6 py-8 text-[13px]'"
    >
        <p :class="compact ? '' : 'text-[14px] font-medium text-foreground'">
            Aún no hay grafos {{ compact ? 'aquí' : 'en esta vista' }}.
        </p>
        <p class="mt-1.5">
            Un grafo es el mapa del código: módulos, clases y funciones, y quién
            llama a quién. Sirve para ver qué toca cada tarea y qué puede romper
            un cambio. No se genera solo: lo dibuja un agente que tenga el
            repositorio abierto (por ejemplo Claude Code) y lo sube a AIMS.
            Pásale esto:
        </p>
        <div
            class="mt-3 flex items-start gap-2 rounded-md border border-border bg-muted/30 p-3 text-left"
        >
            <p class="flex-1 text-[12.5px] leading-relaxed text-foreground">
                {{ prompt }}
            </p>
            <button
                type="button"
                class="inline-flex min-h-9 shrink-0 items-center gap-1 rounded-md border border-border px-2.5 text-[12.5px] font-medium text-foreground hover:bg-accent"
                data-test="copy-graph-prompt"
                @click="copy"
            >
                <Check v-if="copied" class="size-3.5 text-success" />
                <Copy v-else class="size-3.5" />
                {{ copied ? 'Copiado' : 'Copiar' }}
            </button>
        </div>
        <p v-if="!compact" class="mt-3 text-[12px]">
            Cuando lo suba aparecerá aquí, y también en la página del proyecto,
            hito o tarea al que lo adjunte. Lo ideal es un grafo
            <em>planificado</em> antes de programar una tarea y uno
            <em>implementado</em> al terminarla.
        </p>
    </div>
</template>
