<script setup lang="ts">
import { Head, Link } from '@inertiajs/vue3';
import { ArrowLeft, FileText } from 'lucide-vue-next';
import { formatEuros } from '@/lib/money';

defineProps<{
    offers: Array<{
        number: string;
        title: string;
        sent_at: string | null;
        valid_until: string | null;
        open: boolean;
        pending: number;
        accepted: number;
        total_cents: number;
    }>;
}>();

function date(iso: string): string {
    return new Date(iso).toLocaleDateString('es-ES', {
        day: 'numeric',
        month: 'short',
        year: 'numeric',
    });
}
</script>

<template>
    <Head title="Ofertas" />

    <Link
        href="/portal"
        class="inline-flex items-center gap-1 text-[12.5px] text-muted-foreground hover:text-foreground"
    >
        <ArrowLeft class="size-3.5" /> Tus proyectos
    </Link>
    <h1 class="mt-2 text-xl font-semibold">Ofertas</h1>

    <div
        v-if="offers.length === 0"
        class="mt-6 rounded-lg border border-dashed border-border p-8 text-center text-[13.5px] text-muted-foreground"
    >
        No tienes ofertas por ahora.
    </div>
    <ul v-else class="mt-5 space-y-2">
        <li v-for="o in offers" :key="o.number">
            <Link
                :href="`/portal/ofertas/${o.number}`"
                class="flex items-center gap-3 rounded-lg border border-border bg-card px-4 py-3 hover:border-primary/40"
            >
                <FileText class="size-4 text-muted-foreground" />
                <div class="min-w-0">
                    <div class="text-[14px] font-medium">{{ o.title }}</div>
                    <div class="text-[12px] text-muted-foreground">
                        {{ o.number }}
                        <template v-if="o.sent_at"
                            >· {{ date(o.sent_at) }}</template
                        >
                        <template v-if="o.valid_until">
                            · válida hasta {{ date(o.valid_until) }}</template
                        >
                    </div>
                </div>
                <div class="ml-auto text-right">
                    <div class="text-[13.5px] font-medium tabular-nums">
                        {{ formatEuros(o.total_cents) }}
                    </div>
                    <div
                        class="text-[12px]"
                        :class="
                            o.open && o.pending
                                ? 'text-primary'
                                : 'text-muted-foreground'
                        "
                    >
                        <template v-if="o.open && o.pending"
                            >{{ o.pending }} por decidir</template
                        >
                        <template v-else-if="!o.open">Cerrada</template>
                        <template v-else>{{ o.accepted }} aceptados</template>
                    </div>
                </div>
            </Link>
        </li>
    </ul>
</template>
