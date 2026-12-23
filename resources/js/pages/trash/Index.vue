<script setup lang="ts">
import { Head, Link, router } from '@inertiajs/vue3';
import { Loader2, RotateCcw, Trash2 } from 'lucide-vue-next';
import { computed, ref } from 'vue';
import { toast } from 'vue-sonner';
import ProjectIcon from '@/components/repo/ProjectIcon.vue';
import {
    Dialog,
    DialogClose,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { useWorkspaceRole } from '@/composables/useWorkspaceRole';

type TrashedProject = {
    id: number;
    name: string;
    slug: string;
    color: string | null;
    icon: string | null;
    state: string | null;
    deleted_at: string | null;
    issues_count: number;
    lead: { id: number; name: string; email: string } | null;
};

const props = defineProps<{
    projects: TrashedProject[];
}>();

const projects = computed<TrashedProject[]>(() => props.projects ?? []);
const { role, isAdmin } = useWorkspaceRole();

function fmtDate(iso: string | null): string {
    if (!iso) {
        return '—';
    }

    return new Date(iso).toLocaleString('es-ES', {
        year: 'numeric',
        month: 'short',
        day: 'numeric',
        hour: '2-digit',
        minute: '2-digit',
    });
}

function relativeTime(iso: string | null): string {
    if (!iso) {
        return '';
    }

    const diff = Math.max(0, Date.now() - new Date(iso).getTime());
    const m = Math.floor(diff / 60000);

    if (m < 60) {
        return `hace ${m} min`;
    }

    const h = Math.floor(m / 60);

    if (h < 24) {
        return `hace ${h} h`;
    }

    const days = Math.floor(h / 24);

    if (days < 30) {
        return `hace ${days} d`;
    }

    return fmtDate(iso);
}

const restoringSlug = ref<string | null>(null);
function restore(p: TrashedProject) {
    restoringSlug.value = p.slug;
    router.post(
        `/projects/${p.slug}/restore`,
        {},
        {
            preserveScroll: false,
            onSuccess: () => {
                toast.success(`«${p.name}» restaurado`);
            },
            onError: () => {
                toast.error('No se pudo restaurar el proyecto');
            },
            onFinish: () => {
                restoringSlug.value = null;
            },
        },
    );
}

const forceTarget = ref<TrashedProject | null>(null);
const forceSubmitting = ref<boolean>(false);
const forceDialogOpen = ref<boolean>(false);

function askForceDelete(p: TrashedProject) {
    forceTarget.value = p;
    forceDialogOpen.value = true;
}
function confirmForceDelete() {
    const p = forceTarget.value;

    if (!p) {
        return;
    }

    forceSubmitting.value = true;
    router.delete(`/projects/${p.slug}/force`, {
        preserveScroll: false,
        onSuccess: () => {
            toast.success(`«${p.name}» eliminado definitivamente`);
            forceDialogOpen.value = false;
            forceTarget.value = null;
        },
        onError: () => {
            toast.error('No se pudo eliminar el proyecto definitivamente');
        },
        onFinish: () => {
            forceSubmitting.value = false;
        },
    });
}
</script>

<template>
    <Head title="Papelera" />

    <div class="flex h-full min-h-0 flex-1 flex-col overflow-hidden">
        <header
            class="flex shrink-0 items-center justify-between gap-3 border-b border-border px-4 py-2.5"
        >
            <div class="flex min-w-0 items-center gap-2 text-[12.5px]">
                <Trash2 class="size-4 text-muted-foreground" />
                <h1 class="font-medium text-foreground">Papelera</h1>
                <span class="text-muted-foreground">·</span>
                <span class="text-muted-foreground"
                    >{{ projects.length }}
                    {{ projects.length === 1 ? 'proyecto' : 'proyectos' }}</span
                >
            </div>
        </header>

        <div class="flex-1 overflow-y-auto">
            <div
                v-if="!projects.length"
                class="flex h-full flex-col items-center justify-center gap-2 px-6 py-16 text-center"
            >
                <Trash2 class="size-8 text-muted-foreground/60" />
                <h2 class="text-base font-medium text-foreground">
                    La papelera está vacía
                </h2>
                <p class="max-w-sm text-sm text-muted-foreground">
                    Aquí se guardan los proyectos que eliminas. Restáuralos para
                    recuperarlos junto con sus tareas.
                </p>
                <Link
                    href="/projects"
                    class="mt-3 rounded-md bg-foreground px-3 py-1.5 text-[13px] font-medium text-background hover:opacity-90"
                >
                    Volver a proyectos
                </Link>
            </div>

            <ul v-else class="divide-y divide-border">
                <li
                    v-for="p in projects"
                    :key="p.id"
                    class="grid grid-cols-[auto_1fr_auto_auto_auto] items-center gap-3 px-4 py-2.5"
                >
                    <ProjectIcon
                        :icon="p.icon"
                        :color="p.color"
                        :size="20"
                        rounded="md"
                    />
                    <div class="min-w-0">
                        <div
                            class="truncate text-[13px] font-medium text-foreground"
                        >
                            {{ p.name }}
                        </div>
                        <div
                            class="truncate text-[11.5px] text-muted-foreground"
                        >
                            {{ p.issues_count }}
                            {{ p.issues_count === 1 ? 'tarea' : 'tareas' }}
                            · eliminado {{ relativeTime(p.deleted_at) }}
                        </div>
                    </div>
                    <span
                        class="hidden rounded-md border border-border bg-card px-2 py-px text-[11px] text-muted-foreground tabular-nums lg:inline-block"
                        :title="fmtDate(p.deleted_at)"
                    >
                        {{ fmtDate(p.deleted_at) }}
                    </span>
                    <button
                        v-if="role !== 'guest'"
                        type="button"
                        class="inline-flex items-center gap-1.5 rounded-md border border-border bg-card px-2.5 py-1 text-[12.5px] text-foreground transition-colors hover:bg-accent disabled:opacity-50"
                        :disabled="restoringSlug === p.slug"
                        @click="restore(p)"
                    >
                        <Loader2
                            v-if="restoringSlug === p.slug"
                            class="size-3.5 animate-spin"
                        />
                        <RotateCcw v-else class="size-3.5" />
                        Restaurar
                    </button>
                    <button
                        v-if="isAdmin"
                        type="button"
                        class="inline-flex items-center gap-1.5 rounded-md border border-destructive/30 bg-destructive/10 px-2.5 py-1 text-[12.5px] text-destructive transition-colors hover:bg-destructive/20"
                        @click="askForceDelete(p)"
                    >
                        <Trash2 class="size-3.5" />
                        Eliminar definitivamente
                    </button>
                </li>
            </ul>
        </div>

        <Dialog v-model:open="forceDialogOpen">
            <DialogContent class="sm:max-w-[460px]">
                <DialogHeader>
                    <DialogTitle>¿Eliminar definitivamente?</DialogTitle>
                    <DialogDescription>
                        <strong class="text-foreground">{{
                            forceTarget?.name
                        }}</strong>
                        {{ forceTarget?.issues_count === 1 ? 'y su' : 'y sus' }}
                        {{ forceTarget?.issues_count ?? 0 }}
                        {{
                            forceTarget?.issues_count === 1 ? 'tarea' : 'tareas'
                        }}
                        se eliminarán definitivamente. No se puede deshacer.
                    </DialogDescription>
                </DialogHeader>
                <DialogFooter>
                    <DialogClose
                        class="rounded-md px-3 py-1.5 text-[13px] text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
                    >
                        Cancelar
                    </DialogClose>
                    <button
                        type="button"
                        :disabled="forceSubmitting"
                        class="inline-flex items-center gap-1.5 rounded-md bg-destructive/90 px-3 py-1.5 text-[13px] font-medium text-white transition-opacity hover:opacity-90 disabled:opacity-50"
                        @click="confirmForceDelete"
                    >
                        <Loader2
                            v-if="forceSubmitting"
                            class="size-3.5 animate-spin"
                        />
                        <Trash2 v-else class="size-3.5" />
                        {{
                            forceSubmitting
                                ? 'Eliminando…'
                                : 'Eliminar definitivamente'
                        }}
                    </button>
                </DialogFooter>
            </DialogContent>
        </Dialog>
    </div>
</template>
