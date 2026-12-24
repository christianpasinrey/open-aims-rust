<script setup lang="ts">
import type { InertiaForm } from '@inertiajs/vue3';
import { toRef } from 'vue';
import InputError from '@/components/InputError.vue';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';

export type ClientFormData = {
    type: 'persona' | 'empresa';
    first_name: string;
    last_name: string;
    company_name: string;
    tax_id: string;
    email: string;
    phone: string;
    notes: string;
};

const props = defineProps<{ form: InertiaForm<ClientFormData> }>();

// The parent owns the Inertia form; this component edits its fields.
const form = toRef(props, 'form');
</script>

<template>
    <div class="grid gap-4">
        <div
            class="inline-flex w-fit rounded-md border border-border p-0.5 text-[13px]"
            role="radiogroup"
            aria-label="Tipo de cliente"
        >
            <button
                v-for="opt in [
                    { v: 'persona', l: 'Persona' },
                    { v: 'empresa', l: 'Empresa' },
                ] as const"
                :key="opt.v"
                type="button"
                role="radio"
                :aria-checked="form.type === opt.v"
                class="rounded px-3 py-1 transition-colors"
                :class="
                    form.type === opt.v
                        ? 'bg-primary text-primary-foreground'
                        : 'text-muted-foreground hover:text-foreground'
                "
                @click="form.type = opt.v"
            >
                {{ opt.l }}
            </button>
        </div>

        <div v-if="form.type === 'persona'" class="grid gap-4 sm:grid-cols-2">
            <div class="grid gap-1.5">
                <Label for="first_name">Nombre</Label>
                <Input id="first_name" v-model="form.first_name" />
                <InputError :message="form.errors.first_name" />
            </div>
            <div class="grid gap-1.5">
                <Label for="last_name">Apellidos</Label>
                <Input id="last_name" v-model="form.last_name" />
                <InputError :message="form.errors.last_name" />
            </div>
        </div>
        <div v-else class="grid gap-1.5">
            <Label for="company_name">Razón social</Label>
            <Input id="company_name" v-model="form.company_name" />
            <InputError :message="form.errors.company_name" />
        </div>

        <div class="grid gap-4 sm:grid-cols-2">
            <div class="grid gap-1.5">
                <Label for="email">Email</Label>
                <Input id="email" v-model="form.email" type="email" />
                <InputError :message="form.errors.email" />
            </div>
            <div class="grid gap-1.5">
                <Label for="tax_id"
                    >NIF/CIF
                    <span class="text-muted-foreground">(opcional)</span></Label
                >
                <Input id="tax_id" v-model="form.tax_id" />
                <InputError :message="form.errors.tax_id" />
            </div>
            <div class="grid gap-1.5">
                <Label for="phone"
                    >Teléfono
                    <span class="text-muted-foreground">(opcional)</span></Label
                >
                <Input id="phone" v-model="form.phone" type="tel" />
                <InputError :message="form.errors.phone" />
            </div>
        </div>

        <div class="grid gap-1.5">
            <Label for="notes"
                >Notas
                <span class="text-muted-foreground"
                    >(solo para el equipo)</span
                ></Label
            >
            <textarea
                id="notes"
                v-model="form.notes"
                rows="3"
                class="rounded-md border border-input bg-transparent px-3 py-2 text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring/40"
            />
            <InputError :message="form.errors.notes" />
        </div>
    </div>
</template>
