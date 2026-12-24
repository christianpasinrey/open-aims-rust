<script setup lang="ts">
import { ExternalLink, FileText, Palette, X } from 'lucide-vue-next';
import { computed } from 'vue';
import { safeHref } from '@/lib/safeHref';
import type { WorkLink } from './types';

const props = withDefaults(
    defineProps<{ links: WorkLink[]; removable?: boolean }>(),
    { removable: false },
);
const emit = defineEmits<{ remove: [link: WorkLink] }>();

const order = ['probar', 'diseno', 'documento'];
const sorted = computed(() =>
    props.links
        .filter((link) => safeHref(link.url))
        .sort(
            (a, b) => order.indexOf(a.kind ?? '') - order.indexOf(b.kind ?? ''),
        ),
);

const icons = {
    probar: ExternalLink,
    diseno: Palette,
    documento: FileText,
} as const;

const kindLabel: Record<string, string> = {
    probar: 'Para probar',
    diseno: 'Diseño',
    documento: 'Documento',
};

function host(url: string): string {
    try {
        return new URL(url).host;
    } catch {
        return url;
    }
}
</script>

<template>
    <ul class="flex flex-wrap gap-2" data-test="work-links">
        <li
            v-for="l in sorted"
            :key="l.id"
            class="flex max-w-full items-stretch rounded-lg border border-border"
        >
            <a
                :href="l.url"
                target="_blank"
                rel="noopener noreferrer"
                class="flex min-h-11 min-w-0 items-center gap-2.5 rounded-lg px-3 py-1.5 hover:bg-accent"
                :title="l.url"
            >
                <component
                    :is="icons[l.kind ?? 'probar']"
                    class="size-4 shrink-0"
                    :class="
                        l.kind === 'probar'
                            ? 'text-brand'
                            : 'text-muted-foreground'
                    "
                />
                <span class="min-w-0">
                    <span class="block truncate text-[13.5px] font-medium">{{
                        l.name
                    }}</span>
                    <span
                        class="block truncate text-[12px] text-muted-foreground"
                        >{{ kindLabel[l.kind ?? 'probar'] }} en
                        {{ host(l.url) }}</span
                    >
                </span>
            </a>
            <button
                v-if="removable"
                type="button"
                class="flex w-9 shrink-0 items-center justify-center rounded-lg text-muted-foreground hover:bg-accent hover:text-destructive"
                :aria-label="`Quitar ${l.name}`"
                @click="emit('remove', l)"
            >
                <X class="size-3.5" />
            </button>
        </li>
    </ul>
</template>
