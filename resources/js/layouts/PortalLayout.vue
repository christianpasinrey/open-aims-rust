<script setup lang="ts">
import { Link, router, usePage } from '@inertiajs/vue3';
import { Eye, LogOut } from 'lucide-vue-next';
import { computed } from 'vue';
import AppLogoIcon from '@/components/AppLogoIcon.vue';
import { Toaster } from '@/components/ui/sonner';

// Portal for client contacts: no staff sidebar, no workspace chrome.
const page = usePage();

// Set when a teammate is looking at the portal as this client (read-only).
const preview = computed(
    () =>
        (page.props.portal_preview ?? null) as {
            client_id: number;
            client_name: string;
            contact_name: string | null;
        } | null,
);

function leavePreview(): void {
    if (preview.value) {
        router.delete(`/clients/${preview.value.client_id}/preview`);
    }
}

const userName = computed(
    () => (page.props.auth as { user?: { name?: string } })?.user?.name ?? '',
);

function logout(): void {
    router.post('/logout');
}
</script>

<template>
    <div class="min-h-svh bg-background text-foreground">
        <div
            v-if="preview"
            class="sticky top-0 z-40 bg-primary text-primary-foreground"
            data-test="portal-preview"
        >
            <div
                class="mx-auto flex max-w-5xl flex-wrap items-center gap-x-3 gap-y-1 px-5 py-2 text-[13px]"
            >
                <Eye class="size-4 shrink-0" />
                <span class="min-w-0 flex-1"
                    >Ves el portal como
                    <strong class="font-semibold">{{
                        preview.client_name
                    }}</strong
                    >. Solo lectura.</span
                >
                <button
                    type="button"
                    class="min-h-8 rounded-md border border-current px-3 font-medium hover:opacity-80"
                    @click="leavePreview"
                >
                    Volver a mi panel
                </button>
            </div>
        </div>
        <header class="border-b border-border bg-sidebar">
            <div class="mx-auto flex max-w-5xl items-center gap-3 px-5 py-3">
                <Link href="/portal" class="flex items-center gap-2">
                    <AppLogoIcon class="size-6 text-primary" />
                    <span class="text-[14px] font-semibold"
                        >Portal de proyectos</span
                    >
                </Link>
                <nav class="ml-4 flex items-center gap-1 text-[13px]">
                    <Link
                        href="/portal"
                        class="rounded-md px-2 py-1 text-muted-foreground hover:bg-accent hover:text-foreground"
                        >Proyectos</Link
                    >
                    <Link
                        href="/portal/ofertas"
                        class="rounded-md px-2 py-1 text-muted-foreground hover:bg-accent hover:text-foreground"
                        >Ofertas</Link
                    >
                </nav>
                <span
                    v-if="preview"
                    class="ml-auto text-[13px] text-muted-foreground"
                    >{{ preview.contact_name ?? preview.client_name }}</span
                >
                <div v-else class="ml-auto flex items-center gap-3">
                    <Link
                        href="/settings/profile"
                        class="text-[13px] text-muted-foreground hover:text-foreground"
                        :title="`Mi cuenta (${userName})`"
                        >{{ userName }}</Link
                    >
                    <button
                        type="button"
                        class="inline-flex items-center gap-1.5 rounded-md px-2 py-1 text-[12.5px] text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
                        @click="logout"
                    >
                        <LogOut class="size-3.5" />
                        Cerrar sesión
                    </button>
                </div>
            </div>
        </header>
        <main class="mx-auto max-w-5xl px-5 py-8">
            <slot />
        </main>
        <Toaster />
    </div>
</template>
