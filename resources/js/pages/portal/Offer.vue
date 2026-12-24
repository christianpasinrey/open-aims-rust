<script setup lang="ts">
import { Head, Link, router } from '@inertiajs/vue3';
import { ArrowLeft, Clock, Link2 } from 'lucide-vue-next';
import { computed } from 'vue';
import DeckFrame from '@/components/clients/DeckFrame.vue';
import StoryItem from '@/components/portal/StoryItem.vue';
import TaskFold from '@/components/portal/TaskFold.vue';
import type { Story, TaskSummary } from '@/components/portal/types';
import MarkdownContent from '@/components/repo/MarkdownContent.vue';
import { formatEuros, PACKAGE_STATUS, vatCents } from '@/lib/money';

type Pkg = {
    id: number;
    title: string;
    description: string | null;
    price_cents: number;
    lead_time_days: number | null;
    status: 'pending' | 'accepted' | 'rejected';
    stories: Story[];
    tasks: TaskSummary[];
    requires: Array<{ id: number; title: string; status: string }>;
};

const props = defineProps<{
    deck_url: string | null;
    offer: {
        number: string;
        title: string;
        intro: string | null;
        vat_rate: number;
        valid_until: string | null;
        open: boolean;
        packages: Pkg[];
    };
}>();

const accepted = computed(() =>
    props.offer.packages.filter((p) => p.status === 'accepted'),
);
const acceptedNet = computed(() =>
    accepted.value.reduce((s, p) => s + p.price_cents, 0),
);
// VAT per package, then summed: the same convention as the team's view.
const acceptedVat = computed(() =>
    accepted.value.reduce(
        (s, p) => s + vatCents(p.price_cents, props.offer.vat_rate),
        0,
    ),
);

function decide(p: Pkg, action: 'aceptar' | 'rechazar'): void {
    const verb = action === 'aceptar' ? 'aceptar' : 'rechazar';
    const pending = p.requires.filter((r) => r.status !== 'accepted');
    const note =
        action === 'aceptar' && pending.length
            ? `\n\nOjo: este paquete necesita antes ${pending.map((r) => `«${r.title}»`).join(', ')}. No se podrá empezar hasta que esté aceptado y terminado.`
            : '';

    if (!confirm(`¿Seguro que quieres ${verb} «${p.title}»?${note}`)) {
        return;
    }

    router.post(
        `/portal/ofertas/${props.offer.number}/paquetes/${p.id}/${action}`,
        {},
        { preserveScroll: true },
    );
}

function date(iso: string): string {
    return new Date(iso).toLocaleDateString('es-ES', {
        day: 'numeric',
        month: 'long',
        year: 'numeric',
    });
}
</script>

<template>
    <Head :title="offer.title" />

    <Link
        href="/portal/ofertas"
        class="inline-flex items-center gap-1 text-[12.5px] text-muted-foreground hover:text-foreground"
    >
        <ArrowLeft class="size-3.5" /> Ofertas
    </Link>
    <div class="mt-2 text-[12.5px] text-muted-foreground">
        Oferta {{ offer.number }}
        <template v-if="offer.valid_until">
            · válida hasta el {{ date(offer.valid_until) }}</template
        >
    </div>
    <h1 class="mt-1 text-xl font-semibold">{{ offer.title }}</h1>
    <div v-if="offer.intro" class="mt-3 text-[14px]">
        <MarkdownContent :source="offer.intro" />
    </div>

    <DeckFrame
        v-if="deck_url"
        :url="deck_url"
        :title="`Presentación: ${offer.title}`"
        class="mt-5"
    />

    <div
        v-if="!offer.open"
        class="mt-5 rounded-lg border border-border bg-muted p-3 text-[13.5px] text-muted-foreground"
    >
        Esta oferta está cerrada y ya no admite cambios.
    </div>

    <p class="mt-6 text-[13px] text-muted-foreground">
        Cada paquete se acepta o rechaza por separado. Los precios no incluyen
        IVA ({{ offer.vat_rate }} %).
    </p>

    <section
        v-for="p in offer.packages"
        :key="p.id"
        class="mt-3 rounded-lg border border-border bg-card"
    >
        <header class="flex flex-wrap items-start gap-3 p-4">
            <div class="min-w-0 flex-1">
                <div class="flex items-center gap-2">
                    <h2 class="text-[15px] font-medium">{{ p.title }}</h2>
                    <span
                        class="rounded px-1.5 py-0.5 text-[11.5px]"
                        :class="PACKAGE_STATUS[p.status].class"
                        >{{ PACKAGE_STATUS[p.status].label }}</span
                    >
                </div>
                <div
                    class="mt-1 flex flex-wrap gap-x-3 text-[12.5px] text-muted-foreground"
                >
                    <span
                        v-if="p.lead_time_days"
                        class="inline-flex items-center gap-1"
                        ><Clock class="size-3.5" /> Plazo:
                        {{ p.lead_time_days }} días</span
                    >
                    <span
                        v-for="r in p.requires"
                        :key="r.id"
                        class="inline-flex items-center gap-1"
                        :class="r.status === 'accepted' ? '' : 'text-warning'"
                        ><Link2 class="size-3.5" /> Requiere «{{
                            r.title
                        }}»</span
                    >
                </div>
            </div>
            <div class="text-right">
                <div class="text-[16px] font-semibold tabular-nums">
                    {{ formatEuros(p.price_cents) }}
                </div>
                <div class="text-[12px] text-muted-foreground tabular-nums">
                    {{
                        formatEuros(
                            p.price_cents +
                                vatCents(p.price_cents, offer.vat_rate),
                        )
                    }}
                    con IVA
                </div>
            </div>
        </header>
        <div v-if="p.description" class="px-4 pb-2 text-[13.5px]">
            <MarkdownContent :source="p.description" />
        </div>
        <div
            v-if="p.stories.length"
            class="divide-y divide-border border-t border-border"
        >
            <StoryItem v-for="(s, si) in p.stories" :key="si" :story="s" />
        </div>
        <div v-if="p.tasks.length" class="border-t border-border px-4 py-2">
            <TaskFold
                :tasks="p.tasks"
                :label="
                    p.stories.length
                        ? `Otras tareas (${p.tasks.length})`
                        : p.tasks.length === 1
                          ? '1 tarea'
                          : `${p.tasks.length} tareas`
                "
                :open="!p.stories.length && p.tasks.length <= 8"
            />
        </div>
        <footer
            v-if="offer.open && p.status === 'pending'"
            class="flex justify-end gap-2 border-t border-border px-4 py-2.5"
        >
            <button
                type="button"
                class="rounded-md px-3 py-1.5 text-[13px] text-muted-foreground hover:bg-accent hover:text-foreground"
                @click="decide(p, 'rechazar')"
            >
                Rechazar
            </button>
            <button
                type="button"
                class="rounded-md bg-primary px-3 py-1.5 text-[13px] font-medium text-primary-foreground hover:bg-primary/90"
                @click="decide(p, 'aceptar')"
            >
                Aceptar paquete
            </button>
        </footer>
    </section>

    <div
        class="mt-5 flex justify-end gap-6 rounded-lg border border-border bg-muted/40 px-4 py-3 text-[13.5px]"
    >
        <span class="text-muted-foreground">Aceptado hasta ahora</span>
        <span class="font-medium tabular-nums">{{
            formatEuros(acceptedNet)
        }}</span>
        <span class="text-muted-foreground tabular-nums"
            >{{ formatEuros(acceptedNet + acceptedVat) }} con IVA</span
        >
    </div>
</template>
