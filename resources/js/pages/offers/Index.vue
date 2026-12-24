<script setup lang="ts">
import { Head, Link, useForm } from '@inertiajs/vue3';
import { FileText, Plus } from 'lucide-vue-next';
import { ref } from 'vue';
import InputError from '@/components/InputError.vue';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { formatEuros, toNumber } from '@/lib/money';

defineProps<{
    offers: Array<{
        id: number;
        number: string;
        title: string;
        client: string | null;
        status: 'draft' | 'sent';
        subtotal_cents: number;
        accepted_cents: number;
        counts: { pending: number; accepted: number; rejected: number };
    }>;
    clients: Array<{ id: number; name: string }>;
}>();

const open = ref(false);
const form = useForm({
    client_id: '',
    title: '',
    vat_rate: 21,
    valid_until: '',
});

function create(): void {
    form.transform((data) => ({
        ...data,
        vat_rate: toNumber(data.vat_rate),
    })).post('/offers', { onSuccess: () => (open.value = false) });
}
</script>

<template>
    <Head title="Ofertas" />

    <div class="flex h-full flex-1 flex-col overflow-hidden">
        <header
            class="flex shrink-0 items-center gap-3 border-b border-border px-5 py-3"
        >
            <FileText class="size-4 text-muted-foreground" />
            <h1 class="text-[13px] font-medium">Ofertas</h1>
            <Button size="sm" class="ml-auto h-7" @click="open = true">
                <Plus class="size-3.5" /> Nueva oferta
            </Button>
        </header>

        <div class="flex-1 overflow-y-auto">
            <div
                v-if="offers.length === 0"
                class="m-5 rounded-lg border border-dashed border-border p-10 text-center text-[13.5px] text-muted-foreground"
            >
                Aún no hay ofertas. Agrupa tareas de un cliente en paquetes con
                precio y plazo, y envíaselas para que las acepte.
            </div>
            <ul v-else>
                <li v-for="o in offers" :key="o.id">
                    <Link
                        :href="`/offers/${o.id}`"
                        class="flex items-center gap-3 border-b border-border px-5 py-2.5 text-[13.5px] hover:bg-accent"
                    >
                        <span
                            class="w-[74px] font-mono text-[12px] text-muted-foreground"
                            >{{ o.number }}</span
                        >
                        <span class="font-medium">{{ o.title }}</span>
                        <span class="text-muted-foreground">{{
                            o.client
                        }}</span>
                        <span
                            v-if="o.status === 'draft'"
                            class="rounded bg-muted px-1.5 text-[11px] text-muted-foreground"
                            >Borrador</span
                        >
                        <span v-else class="text-[12px] text-muted-foreground"
                            >{{ o.counts.accepted }}
                            {{
                                o.counts.accepted === 1
                                    ? 'aceptado'
                                    : 'aceptados'
                            }},
                            {{ o.counts.pending }}
                            {{
                                o.counts.pending === 1
                                    ? 'pendiente'
                                    : 'pendientes'
                            }},
                            {{ o.counts.rejected }}
                            {{
                                o.counts.rejected === 1
                                    ? 'rechazado'
                                    : 'rechazados'
                            }}</span
                        >
                        <span class="ml-auto text-right tabular-nums">
                            <span
                                v-if="o.status === 'sent'"
                                class="text-[#2f6f4a] dark:text-[#7fc79c]"
                                >{{ formatEuros(o.accepted_cents) }} /
                            </span>
                            {{ formatEuros(o.subtotal_cents) }}
                        </span>
                    </Link>
                </li>
            </ul>
        </div>

        <Dialog v-model:open="open">
            <DialogContent class="sm:max-w-[480px]">
                <DialogHeader>
                    <DialogTitle>Nueva oferta</DialogTitle>
                </DialogHeader>
                <form
                    id="new-offer"
                    class="grid gap-4"
                    @submit.prevent="create"
                >
                    <div class="grid gap-1.5">
                        <Label for="client_id">Cliente</Label>
                        <select
                            id="client_id"
                            v-model="form.client_id"
                            class="rounded-md border border-input px-2 py-2 text-sm"
                        >
                            <option value="" disabled>Elige un cliente…</option>
                            <option
                                v-for="c in clients"
                                :key="c.id"
                                :value="c.id"
                            >
                                {{ c.name }}
                            </option>
                        </select>
                        <InputError :message="form.errors.client_id" />
                    </div>
                    <div class="grid gap-1.5">
                        <Label for="title">Título</Label>
                        <Input
                            id="title"
                            v-model="form.title"
                            placeholder="Fase 1: reservas online"
                        />
                        <InputError :message="form.errors.title" />
                    </div>
                    <div class="grid grid-cols-2 gap-4">
                        <div class="grid gap-1.5">
                            <Label for="vat_rate">IVA (%)</Label>
                            <Input
                                id="vat_rate"
                                v-model="form.vat_rate"
                                type="number"
                                min="0"
                                max="100"
                            />
                            <InputError :message="form.errors.vat_rate" />
                        </div>
                        <div class="grid gap-1.5">
                            <Label for="valid_until">Válida hasta</Label>
                            <Input
                                id="valid_until"
                                v-model="form.valid_until"
                                type="date"
                            />
                            <InputError :message="form.errors.valid_until" />
                        </div>
                    </div>
                </form>
                <DialogFooter>
                    <Button variant="ghost" @click="open = false"
                        >Cancelar</Button
                    >
                    <Button
                        type="submit"
                        form="new-offer"
                        :disabled="form.processing"
                        >Crear borrador</Button
                    >
                </DialogFooter>
            </DialogContent>
        </Dialog>
    </div>
</template>
