<script setup lang="ts">
import { Head, Link, router } from '@inertiajs/vue3';
import { ArrowDown, ArrowUp, ListOrdered, Lock } from 'lucide-vue-next';
import { formatEuros } from '@/lib/money';

type PlanRow = {
    id: number;
    title: string;
    price_cents: number;
    lead_time_days: number | null;
    offer: { id: number; number: string; title: string };
    client: string | null;
    status: 'blocked' | 'ready' | 'in_progress' | 'done';
    blocked_by: Array<{ id: number; title: string; status: string }>;
    progress: { total: number; completed: number };
};

const props = defineProps<{
    packages: PlanRow[];
    summary: {
        pending: number;
        accepted: number;
        rejected: number;
        accepted_cents: number;
        pending_cents: number;
    };
}>();

const STATUS: Record<PlanRow['status'], { label: string; class: string }> = {
    ready: { label: 'Listo para empezar', class: 'bg-primary/10 text-primary' },
    in_progress: {
        label: 'En curso',
        class: 'bg-warning/15 text-warning ',
    },
    blocked: { label: 'Bloqueado', class: 'bg-muted text-muted-foreground' },
    done: {
        label: 'Terminado',
        class: 'bg-[#3f8f5f]/15 text-[#2f6f4a] dark:text-[#7fc79c]',
    },
};

function paquetes(n: number): string {
    return `${n} ${n === 1 ? 'paquete' : 'paquetes'}`;
}

function move(index: number, delta: number): void {
    const ids = props.packages.map((p) => p.id);
    const [id] = ids.splice(index, 1);
    ids.splice(index + delta, 0, id!);
    router.put('/plan/order', { package_ids: ids }, { preserveScroll: true });
}

function why(b: { title: string; status: string }): string {
    return b.status === 'accepted'
        ? `«${b.title}» sin terminar`
        : b.status === 'rejected'
          ? `«${b.title}» rechazado por el cliente`
          : `«${b.title}» sin aceptar`;
}
</script>

<template>
    <Head title="Plan de desarrollo" />

    <div class="flex h-full flex-1 flex-col overflow-hidden">
        <header
            class="flex shrink-0 items-center gap-3 border-b border-border px-5 py-3"
        >
            <ListOrdered class="size-4 text-muted-foreground" />
            <h1 class="text-[13px] font-medium">Plan de desarrollo</h1>
        </header>

        <div class="flex-1 overflow-y-auto px-5 py-6">
            <div class="mx-auto max-w-4xl">
                <div class="grid gap-3 sm:grid-cols-3">
                    <div class="rounded-lg border border-border bg-card p-3">
                        <div class="text-[12px] text-muted-foreground">
                            Aceptados
                        </div>
                        <div class="text-lg font-semibold tabular-nums">
                            {{ formatEuros(summary.accepted_cents) }}
                        </div>
                        <div class="text-[12px] text-muted-foreground">
                            {{ paquetes(summary.accepted) }}
                        </div>
                    </div>
                    <div class="rounded-lg border border-border bg-card p-3">
                        <div class="text-[12px] text-muted-foreground">
                            Pendientes de decisión
                        </div>
                        <div class="text-lg font-semibold tabular-nums">
                            {{ formatEuros(summary.pending_cents) }}
                        </div>
                        <div class="text-[12px] text-muted-foreground">
                            {{ paquetes(summary.pending) }}
                        </div>
                    </div>
                    <div class="rounded-lg border border-border bg-card p-3">
                        <div class="text-[12px] text-muted-foreground">
                            Rechazados
                        </div>
                        <div class="text-lg font-semibold tabular-nums">
                            {{ summary.rejected }}
                        </div>
                        <div class="text-[12px] text-muted-foreground">
                            {{
                                summary.rejected === 1 ? 'paquete' : 'paquetes'
                            }}
                        </div>
                    </div>
                </div>

                <p class="mt-6 text-[13px] text-muted-foreground">
                    Paquetes aceptados en orden de desarrollo. Las dependencias
                    van siempre primero; entre los demás manda tu orden. Las
                    tareas de un paquete bloqueado no se pueden meter en un
                    sprint ni empezar.
                </p>

                <div
                    v-if="!packages.length"
                    class="mt-4 rounded-lg border border-dashed border-border p-10 text-center text-[13.5px] text-muted-foreground"
                >
                    Todavía no hay paquetes aceptados.
                    <Link href="/offers" class="text-primary hover:underline"
                        >Ver ofertas</Link
                    >
                </div>

                <ol v-else class="mt-4 space-y-2">
                    <li
                        v-for="(p, i) in packages"
                        :key="p.id"
                        class="flex items-center gap-3 rounded-lg border border-border bg-card px-4 py-3"
                        :class="{ 'opacity-70': p.status === 'done' }"
                    >
                        <span
                            class="w-5 text-right text-[12px] text-muted-foreground tabular-nums"
                            >{{ i + 1 }}</span
                        >
                        <div class="min-w-0 flex-1">
                            <div class="flex flex-wrap items-center gap-2">
                                <Lock
                                    v-if="p.status === 'blocked'"
                                    class="size-3.5 text-muted-foreground"
                                />
                                <span class="text-[14px] font-medium">{{
                                    p.title
                                }}</span>
                                <span
                                    class="rounded px-1.5 py-0.5 text-[11px]"
                                    :class="STATUS[p.status].class"
                                    >{{ STATUS[p.status].label }}</span
                                >
                            </div>
                            <div
                                class="mt-0.5 text-[12px] text-muted-foreground"
                            >
                                {{ p.client }} ·
                                <Link
                                    :href="`/offers/${p.offer.id}`"
                                    class="hover:underline"
                                    >{{ p.offer.number }}</Link
                                >
                                · {{ p.progress.completed }}/{{
                                    p.progress.total
                                }}
                                tareas
                                <template v-if="p.lead_time_days">
                                    · {{ p.lead_time_days }} días</template
                                >
                            </div>
                            <div
                                v-if="
                                    p.blocked_by.length && p.status !== 'done'
                                "
                                class="mt-0.5 text-[12px] text-warning"
                            >
                                Espera a: {{ p.blocked_by.map(why).join(', ') }}
                            </div>
                        </div>
                        <span class="text-[13px] tabular-nums">{{
                            formatEuros(p.price_cents)
                        }}</span>
                        <div class="flex flex-col">
                            <button
                                type="button"
                                class="text-muted-foreground hover:text-foreground disabled:opacity-30"
                                :disabled="i === 0"
                                aria-label="Subir"
                                @click="move(i, -1)"
                            >
                                <ArrowUp class="size-3.5" />
                            </button>
                            <button
                                type="button"
                                class="text-muted-foreground hover:text-foreground disabled:opacity-30"
                                :disabled="i === packages.length - 1"
                                aria-label="Bajar"
                                @click="move(i, 1)"
                            >
                                <ArrowDown class="size-3.5" />
                            </button>
                        </div>
                    </li>
                </ol>
            </div>
        </div>
    </div>
</template>
