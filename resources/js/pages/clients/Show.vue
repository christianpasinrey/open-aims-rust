<script setup lang="ts">
import { Head, Link, router, useForm } from '@inertiajs/vue3';
import {
    ArrowLeft,
    Building2,
    Eye,
    FolderKanban,
    Mail,
    User,
    X,
} from 'lucide-vue-next';
import ClientForm from '@/components/clients/ClientForm.vue';
import type { ClientFormData } from '@/components/clients/ClientForm.vue';
import InputError from '@/components/InputError.vue';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';

type ProjectRow = {
    id: number;
    name: string;
    slug: string;
    color: string | null;
};

const props = defineProps<{
    client: {
        id: number;
        type: 'persona' | 'empresa';
        name: string;
        first_name: string | null;
        last_name: string | null;
        company_name: string | null;
        tax_id: string | null;
        email: string;
        phone: string | null;
        notes: string | null;
        archived: boolean;
    };
    projects: ProjectRow[];
    available_projects: ProjectRow[];
    contacts: Array<{ id: number; name: string; email: string }>;
    invitations: Array<{ id: number; email: string; expires_at: string }>;
    can_manage: boolean;
    can_invite: boolean;
}>();

const form = useForm<ClientFormData>({
    type: props.client.type,
    first_name: props.client.first_name ?? '',
    last_name: props.client.last_name ?? '',
    company_name: props.client.company_name ?? '',
    tax_id: props.client.tax_id ?? '',
    email: props.client.email,
    phone: props.client.phone ?? '',
    notes: props.client.notes ?? '',
});

const invite = useForm({ email: '' });

const base = `/clients/${props.client.id}`;

function save(): void {
    form.patch(base, { preserveScroll: true });
}

function attach(projectId: number): void {
    router.put(`${base}/projects/${projectId}`, {}, { preserveScroll: true });
}

function detach(projectId: number): void {
    router.delete(`${base}/projects/${projectId}`, { preserveScroll: true });
}

function sendInvite(): void {
    invite.post(`${base}/invitations`, {
        preserveScroll: true,
        onSuccess: () => invite.reset(),
    });
}

function revoke(userId: number, name: string): void {
    if (
        !confirm(
            `¿Quitar el acceso al portal a ${name}? Sus comentarios se conservan.`,
        )
    ) {
        return;
    }

    router.delete(`${base}/contacts/${userId}`, { preserveScroll: true });
}

function toggleArchive(): void {
    router.post(`${base}/archive`, {}, { preserveScroll: true });
}

function viewAsClient(): void {
    router.post(`${base}/preview`);
}

function formatDate(iso: string): string {
    return new Date(iso).toLocaleDateString('es-ES', {
        day: 'numeric',
        month: 'short',
    });
}
</script>

<template>
    <Head :title="client.name" />

    <div class="flex h-full flex-1 flex-col overflow-hidden">
        <header
            class="flex shrink-0 items-center gap-3 border-b border-border px-5 py-3"
        >
            <Link
                href="/clients"
                class="text-muted-foreground hover:text-foreground"
                aria-label="Volver a clientes"
            >
                <ArrowLeft class="size-4" />
            </Link>
            <Building2
                v-if="client.type === 'empresa'"
                class="size-4 text-muted-foreground"
            />
            <User v-else class="size-4 text-muted-foreground" />
            <h1 class="text-[13px] font-medium">{{ client.name }}</h1>
            <span
                v-if="client.archived"
                class="rounded bg-muted px-1.5 text-[11px] text-muted-foreground"
                >Archivado</span
            >
            <div v-if="can_manage" class="ml-auto flex items-center gap-2">
                <Button
                    v-if="!client.archived"
                    variant="outline"
                    size="sm"
                    class="h-7"
                    data-test="view-as-client"
                    @click="viewAsClient"
                >
                    <Eye class="size-3.5" /> Ver como cliente
                </Button>
                <Button
                    variant="ghost"
                    size="sm"
                    class="h-7"
                    @click="toggleArchive"
                >
                    {{ client.archived ? 'Reactivar' : 'Archivar' }}
                </Button>
            </div>
        </header>

        <div
            class="grid flex-1 gap-8 overflow-y-auto px-5 py-6 lg:grid-cols-[minmax(0,1fr)_360px]"
        >
            <section>
                <h2 class="mb-4 text-[13px] font-medium">Datos del cliente</h2>
                <form @submit.prevent="save">
                    <fieldset :disabled="!can_manage">
                        <ClientForm :form="form" />
                    </fieldset>
                    <div v-if="can_manage" class="mt-4 flex justify-end">
                        <Button
                            type="submit"
                            size="sm"
                            :disabled="form.processing || !form.isDirty"
                            >Guardar cambios</Button
                        >
                    </div>
                </form>
            </section>

            <aside class="flex flex-col gap-8">
                <section>
                    <h2 class="mb-2 text-[13px] font-medium">Proyectos</h2>
                    <ul
                        class="divide-y divide-border rounded-lg border border-border"
                    >
                        <li
                            v-for="p in projects"
                            :key="p.id"
                            class="flex items-center gap-2 px-3 py-2 text-[13px]"
                        >
                            <FolderKanban
                                class="size-3.5"
                                :style="{ color: p.color ?? undefined }"
                            />
                            <Link
                                :href="`/projects/${p.slug}`"
                                class="truncate hover:underline"
                                >{{ p.name }}</Link
                            >
                            <button
                                v-if="can_manage"
                                type="button"
                                class="ml-auto text-muted-foreground hover:text-foreground"
                                :aria-label="`Desvincular ${p.name}`"
                                @click="detach(p.id)"
                            >
                                <X class="size-3.5" />
                            </button>
                        </li>
                        <li
                            v-if="projects.length === 0"
                            class="px-3 py-2 text-[13px] text-muted-foreground"
                        >
                            Sin proyectos asignados.
                        </li>
                    </ul>
                    <select
                        v-if="can_manage && available_projects.length"
                        class="mt-2 w-full rounded-md border border-input px-2 py-1.5 text-[13px]"
                        @change="
                            (e) => {
                                const v = Number(
                                    (e.target as HTMLSelectElement).value,
                                );
                                if (v) attach(v);
                                (e.target as HTMLSelectElement).value = '';
                            }
                        "
                    >
                        <option value="">Asignar un proyecto…</option>
                        <option
                            v-for="p in available_projects"
                            :key="p.id"
                            :value="p.id"
                        >
                            {{ p.name }}
                        </option>
                    </select>
                </section>

                <section>
                    <h2 class="mb-1 text-[13px] font-medium">
                        Acceso al portal
                    </h2>
                    <p class="mb-2 text-[12.5px] text-muted-foreground">
                        Los contactos ven el backlog de sus proyectos y los
                        comentarios marcados como visibles para el cliente.
                    </p>
                    <ul
                        class="divide-y divide-border rounded-lg border border-border"
                    >
                        <li
                            v-for="u in contacts"
                            :key="u.id"
                            class="flex items-center gap-2 px-3 py-2 text-[13px]"
                        >
                            <span class="truncate">{{ u.name }}</span>
                            <span class="truncate text-muted-foreground">{{
                                u.email
                            }}</span>
                            <button
                                v-if="can_invite"
                                type="button"
                                class="ml-auto text-[12px] text-muted-foreground hover:text-destructive"
                                @click="revoke(u.id, u.name)"
                            >
                                Quitar acceso
                            </button>
                        </li>
                        <li
                            v-for="i in invitations"
                            :key="`inv-${i.id}`"
                            class="flex items-center gap-2 px-3 py-2 text-[13px] text-muted-foreground"
                        >
                            <Mail class="size-3.5" />
                            <span class="truncate">{{ i.email }}</span>
                            <span class="ml-auto text-[12px]"
                                >Invitado · caduca
                                {{ formatDate(i.expires_at) }}</span
                            >
                        </li>
                        <li
                            v-if="
                                contacts.length === 0 &&
                                invitations.length === 0
                            "
                            class="px-3 py-2 text-[13px] text-muted-foreground"
                        >
                            Nadie tiene acceso todavía.
                        </li>
                    </ul>
                    <form
                        v-if="can_invite"
                        class="mt-2 flex gap-2"
                        @submit.prevent="sendInvite"
                    >
                        <Input
                            v-model="invite.email"
                            type="email"
                            placeholder="email@cliente.com"
                            class="h-8 text-[13px]"
                            aria-label="Email del contacto"
                        />
                        <Button
                            type="submit"
                            size="sm"
                            class="h-8"
                            :disabled="invite.processing || !invite.email"
                            >Invitar</Button
                        >
                    </form>
                    <InputError :message="invite.errors.email" class="mt-1" />
                </section>
            </aside>
        </div>
    </div>
</template>
