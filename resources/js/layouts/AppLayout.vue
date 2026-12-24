<script setup lang="ts">
import { usePage } from '@inertiajs/vue3';
import { computed } from 'vue';
import KeyboardShortcutsDialog from '@/components/KeyboardShortcutsDialog.vue';
import InlineComposer from '@/components/repo/issues/InlineComposer.vue';
import { useKeyboardShortcuts } from '@/composables/useKeyboardShortcuts';
import AppLayout from '@/layouts/app/AppSidebarLayout.vue';
import PortalLayout from '@/layouts/PortalLayout.vue';
import type { BreadcrumbItem } from '@/types';

const { breadcrumbs = [] } = defineProps<{
    breadcrumbs?: BreadcrumbItem[];
}>();

// Client contacts reach a few shared pages (account settings): show them
// inside the portal chrome, never the team's sidebar and shortcuts.
const page = usePage();
const isClient = computed(
    () =>
        (page.props.auth as { user?: { client_id?: number | null } })?.user
            ?.client_id != null,
);

const { cheatSheetOpen, composerOpen, composerTeamKey, closeComposer } =
    useKeyboardShortcuts();
</script>

<template>
    <PortalLayout v-if="isClient">
        <slot />
    </PortalLayout>
    <AppLayout v-else :breadcrumbs="breadcrumbs">
        <slot />

        <KeyboardShortcutsDialog
            :open="cheatSheetOpen"
            @update:open="cheatSheetOpen = $event"
        />

        <div
            v-if="composerOpen && composerTeamKey"
            class="fixed inset-x-0 top-0 z-50 mx-auto max-w-2xl px-4 pt-4"
        >
            <div
                class="rounded-md border border-border bg-background shadow-lg"
            >
                <InlineComposer
                    :open="composerOpen"
                    :team-key="composerTeamKey"
                    @close="closeComposer"
                />
            </div>
        </div>
    </AppLayout>
</template>
