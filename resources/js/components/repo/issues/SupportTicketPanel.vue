<script setup lang="ts">
import { LifeBuoy, ShieldCheck } from 'lucide-vue-next';

export type SupportTicketInfo = {
    kind: 'incidencia' | 'duda' | 'mejora';
    reporter_name: string | null;
    reporter_email: string | null;
    reporter_external_id: string | null;
    verified: boolean;
    page_url: string | null;
    user_agent: string | null;
    app_version: string | null;
    viewport: string | null;
    files: Array<{ id: number; name: string; url: string }>;
};

defineProps<{ ticket: SupportTicketInfo }>();

const KIND: Record<string, string> = {
    incidencia: 'Incidencia',
    duda: 'Duda',
    mejora: 'Propuesta de mejora',
};
</script>

<template>
    <section
        class="rounded-lg border border-primary/25 bg-primary/5 px-3 py-2.5 text-[12.5px]"
    >
        <h3
            class="mb-1.5 flex items-center gap-1.5 text-[11px] font-medium tracking-wide text-primary uppercase"
        >
            <LifeBuoy class="size-3.5" /> Ticket de soporte ·
            {{ KIND[ticket.kind] }}
        </h3>
        <dl class="grid grid-cols-[88px_1fr] gap-x-2 gap-y-1">
            <dt class="text-muted-foreground">Reportado por</dt>
            <dd class="flex min-w-0 items-center gap-1">
                <span class="truncate">{{ ticket.reporter_name || '—' }}</span>
                <ShieldCheck
                    v-if="ticket.verified"
                    class="size-3.5 shrink-0 text-[#3f8f5f]"
                    aria-label="Identidad verificada por la app"
                />
            </dd>
            <dt class="text-muted-foreground">Email</dt>
            <dd class="truncate">{{ ticket.reporter_email || '—' }}</dd>
            <template v-if="ticket.reporter_external_id">
                <dt class="text-muted-foreground">ID en la app</dt>
                <dd class="truncate font-mono">
                    {{ ticket.reporter_external_id }}
                </dd>
            </template>
            <template v-if="ticket.page_url">
                <dt class="text-muted-foreground">Página</dt>
                <dd class="truncate" :title="ticket.page_url">
                    {{ ticket.page_url }}
                </dd>
            </template>
            <template v-if="ticket.app_version">
                <dt class="text-muted-foreground">Versión</dt>
                <dd>{{ ticket.app_version }}</dd>
            </template>
            <template v-if="ticket.viewport">
                <dt class="text-muted-foreground">Pantalla</dt>
                <dd>{{ ticket.viewport }}</dd>
            </template>
            <template v-if="ticket.user_agent">
                <dt class="text-muted-foreground">Navegador</dt>
                <dd class="truncate" :title="ticket.user_agent">
                    {{ ticket.user_agent }}
                </dd>
            </template>
        </dl>
        <p
            v-if="!ticket.verified"
            class="mt-1.5 text-[11.5px] text-muted-foreground"
        >
            Identidad no verificada: no se le envían correos automáticos.
        </p>
        <div v-if="ticket.files.length" class="mt-2 flex flex-wrap gap-2">
            <a
                v-for="f in ticket.files"
                :key="f.id"
                :href="f.url"
                target="_blank"
                rel="noopener"
                class="block"
            >
                <img
                    :src="f.url"
                    :alt="f.name"
                    class="h-16 w-24 rounded border border-border object-cover"
                />
            </a>
        </div>
    </section>
</template>
