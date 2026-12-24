<script setup lang="ts">
import { Head, Link, useForm } from '@inertiajs/vue3';
import { Briefcase, Building2, Plus, User } from 'lucide-vue-next';
import { ref } from 'vue';
import ClientForm from '@/components/clients/ClientForm.vue';
import type { ClientFormData } from '@/components/clients/ClientForm.vue';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';

type ClientRow = {
    id: number;
    type: 'persona' | 'empresa';
    name: string;
    email: string;
    tax_id: string | null;
    projects_count: number;
    contacts_count: number;
    archived: boolean;
};

defineProps<{ clients: ClientRow[]; can_manage: boolean }>();

const createOpen = ref(false);
const form = useForm<ClientFormData>({
    type: 'empresa',
    first_name: '',
    last_name: '',
    company_name: '',
    tax_id: '',
    email: '',
    phone: '',
    notes: '',
});

function create(): void {
    form.post('/clients', {
        onSuccess: () => {
            createOpen.value = false;
            form.reset();
        },
    });
}
</script>

<template>
    <Head title="Clientes" />

    <div class="flex h-full flex-1 flex-col overflow-hidden">
        <header
            class="flex shrink-0 items-center gap-3 border-b border-border px-5 py-3"
        >
            <Briefcase class="size-4 text-muted-foreground" />
            <h1 class="text-[13px] font-medium">Clientes</h1>
            <span
                v-if="clients.length"
                class="text-[12px] text-muted-foreground"
            >
                {{ clients.length }}
            </span>
            <Button
                v-if="can_manage"
                size="sm"
                class="ml-auto h-7"
                @click="createOpen = true"
            >
                <Plus class="size-3.5" /> Nuevo cliente
            </Button>
        </header>

        <div class="flex-1 overflow-y-auto">
            <div
                v-if="clients.length === 0"
                class="m-5 rounded-lg border border-dashed border-border p-10 text-center text-[13.5px] text-muted-foreground"
            >
                Aún no hay clientes. Crea uno para asignarle proyectos y darle
                acceso a su portal.
            </div>
            <ul v-else>
                <li v-for="c in clients" :key="c.id">
                    <Link
                        :href="`/clients/${c.id}`"
                        class="flex items-center gap-3 border-b border-border px-5 py-2.5 text-[13.5px] hover:bg-accent"
                        :class="{ 'opacity-60': c.archived }"
                    >
                        <Building2
                            v-if="c.type === 'empresa'"
                            class="size-4 text-muted-foreground"
                        />
                        <User v-else class="size-4 text-muted-foreground" />
                        <span class="font-medium">{{ c.name }}</span>
                        <span
                            v-if="c.archived"
                            class="rounded bg-muted px-1.5 text-[11px] text-muted-foreground"
                            >Archivado</span
                        >
                        <span class="text-muted-foreground">{{ c.email }}</span>
                        <span class="ml-auto text-[12px] text-muted-foreground">
                            {{ c.projects_count }}
                            {{
                                c.projects_count === 1
                                    ? 'proyecto'
                                    : 'proyectos'
                            }}
                            · {{ c.contacts_count }}
                            {{
                                c.contacts_count === 1
                                    ? 'contacto'
                                    : 'contactos'
                            }}
                        </span>
                    </Link>
                </li>
            </ul>
        </div>

        <Dialog v-model:open="createOpen">
            <DialogContent class="sm:max-w-[560px]">
                <DialogHeader>
                    <DialogTitle>Nuevo cliente</DialogTitle>
                </DialogHeader>
                <form id="create-client" @submit.prevent="create">
                    <ClientForm :form="form" />
                </form>
                <DialogFooter>
                    <Button variant="ghost" @click="createOpen = false"
                        >Cancelar</Button
                    >
                    <Button
                        type="submit"
                        form="create-client"
                        :disabled="form.processing"
                        >Crear cliente</Button
                    >
                </DialogFooter>
            </DialogContent>
        </Dialog>
    </div>
</template>
