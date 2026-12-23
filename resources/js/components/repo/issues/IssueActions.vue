<script setup lang="ts">
import {
    Archive,
    ChevronDown,
    Copy,
    GitBranch,
    Link as LinkIcon,
    Network,
    Trash2,
} from 'lucide-vue-next';
import { computed, ref } from 'vue';
import { router } from '@inertiajs/vue3';
import { toast } from 'vue-sonner';
import StatusIcon from '@/components/repo/StatusIcon.vue';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuLabel,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Button } from '@/components/ui/button';

type RelatedIssue = {
    identifier: string;
    title: string;
    state: { type: string; color: string } | null;
};

const props = defineProps<{
    identifier: string;
    title: string;
    /** Sibling issues (other open issues in same team), used as duplicate suggestions. */
    related?: RelatedIssue[];
}>();

const branchName = computed(() => {
    const slug = props.title
        .toLowerCase()
        .normalize('NFKD')
        .replace(/[^\w\s-]/g, '')
        .trim()
        .replace(/\s+/g, '-')
        .slice(0, 60);

    return `christianpasinrey/${props.identifier.toLowerCase()}-${slug}`;
});

function copy(text: string, message: string): void {
    if (typeof navigator === 'undefined' || !navigator.clipboard) {
        toast.error('Portapapeles no disponible');

        return;
    }

    navigator.clipboard
        .writeText(text)
        .then(() => toast.success(message))
        .catch(() => toast.error('No se pudo copiar'));
}

function copyLink(): void {
    const url =
        typeof window !== 'undefined'
            ? `${window.location.origin}/issues/${props.identifier}`
            : `/issues/${props.identifier}`;
    copy(url, 'Enlace copiado');
}
function copyId(): void {
    copy(props.identifier, `${props.identifier} copiado`);
}
function copyBranch(): void {
    copy(branchName.value, 'Nombre de rama copiado');
}

const archiving = ref(false);
const confirmDeleteOpen = ref(false);
const deleting = ref(false);

function archiveIssue(): void {
    if (archiving.value) return;
    archiving.value = true;
    router.post(
        `/issues/${props.identifier}/archive`,
        {},
        {
            preserveScroll: true,
            onSuccess: () => toast.success(`${props.identifier} archivada`),
            onError: () => toast.error('No se pudo archivar'),
            onFinish: () => {
                archiving.value = false;
            },
        },
    );
}

function deleteIssue(): void {
    if (deleting.value) return;
    deleting.value = true;
    router.delete(`/issues/${props.identifier}`, {
        preserveScroll: false,
        onSuccess: () => toast.success(`${props.identifier} eliminada`),
        onError: () => toast.error('No se pudo eliminar'),
        onFinish: () => {
            deleting.value = false;
            confirmDeleteOpen.value = false;
        },
    });
}
</script>

<template>
    <div class="ml-auto flex items-center gap-0.5 text-muted-foreground">
        <button
            type="button"
            class="inline-flex size-7 items-center justify-center rounded-md transition-colors hover:bg-accent hover:text-foreground"
            aria-label="Copiar enlace"
            title="Copiar enlace"
            @click="copyLink"
        >
            <LinkIcon class="size-4" />
        </button>
        <button
            type="button"
            class="inline-flex size-7 items-center justify-center rounded-md transition-colors hover:bg-accent hover:text-foreground"
            aria-label="Copiar ID"
            title="Copiar ID"
            @click="copyId"
        >
            <Copy class="size-4" />
        </button>
        <button
            type="button"
            class="inline-flex size-7 items-center justify-center rounded-md transition-colors hover:bg-accent hover:text-foreground"
            aria-label="Copiar nombre de rama"
            title="Copiar nombre de rama"
            @click="copyBranch"
        >
            <GitBranch class="size-4" />
        </button>

        <DropdownMenu>
            <DropdownMenuTrigger as-child>
                <button
                    type="button"
                    class="inline-flex size-7 items-center justify-center rounded-md transition-colors hover:bg-accent hover:text-foreground"
                    aria-label="Marcar como duplicada"
                    title="Relaciones"
                >
                    <Network class="size-4" />
                </button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" class="w-72">
                <DropdownMenuLabel>Marcar como duplicada de…</DropdownMenuLabel>
                <DropdownMenuSeparator />
                <template v-if="related && related.length">
                    <DropdownMenuItem
                        v-for="r in related.slice(0, 5)"
                        :key="r.identifier"
                        disabled
                    >
                        <StatusIcon
                            :type="r.state?.type ?? 'unstarted'"
                            :color="r.state?.color"
                            :size="14"
                        />
                        <span
                            class="font-mono text-[11px] text-muted-foreground"
                            >{{ r.identifier }}</span
                        >
                        <span class="min-w-0 flex-1 truncate">{{
                            r.title
                        }}</span>
                    </DropdownMenuItem>
                </template>
                <DropdownMenuItem v-else disabled
                    >Sin sugerencias</DropdownMenuItem
                >
            </DropdownMenuContent>
        </DropdownMenu>

        <DropdownMenu>
            <DropdownMenuTrigger as-child>
                <button
                    type="button"
                    class="ml-1 inline-flex size-7 items-center justify-center rounded-md transition-colors hover:bg-accent hover:text-foreground"
                    aria-label="Más"
                    title="Más"
                >
                    <ChevronDown class="size-4" />
                </button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" class="w-44">
                <DropdownMenuItem :disabled="archiving" @select="archiveIssue">
                    <Archive class="size-3.5" />
                    <span>{{
                        archiving ? 'Archivando…' : 'Archivar tarea'
                    }}</span>
                </DropdownMenuItem>
                <DropdownMenuItem
                    variant="destructive"
                    @select="confirmDeleteOpen = true"
                >
                    <Trash2 class="size-3.5" />
                    <span>Eliminar tarea</span>
                </DropdownMenuItem>
            </DropdownMenuContent>
        </DropdownMenu>

        <Dialog v-model:open="confirmDeleteOpen">
            <DialogContent class="sm:max-w-md">
                <DialogHeader>
                    <DialogTitle>¿Eliminar {{ identifier }}?</DialogTitle>
                    <DialogDescription>
                        Se eliminarán para siempre la tarea, sus comentarios y
                        las PR vinculadas. Esta acción no se puede deshacer.
                    </DialogDescription>
                </DialogHeader>
                <DialogFooter>
                    <Button
                        variant="ghost"
                        :disabled="deleting"
                        @click="confirmDeleteOpen = false"
                    >
                        Cancelar
                    </Button>
                    <Button
                        variant="destructive"
                        :disabled="deleting"
                        @click="deleteIssue"
                    >
                        {{ deleting ? 'Eliminando…' : 'Eliminar tarea' }}
                    </Button>
                </DialogFooter>
            </DialogContent>
        </Dialog>
    </div>
</template>
