<script setup lang="ts">
import type { FormDataConvertible } from '@inertiajs/core';
import { Head, Link, router } from '@inertiajs/vue3';
import { Calendar, Plus, SlidersHorizontal } from 'lucide-vue-next';
import { computed, ref } from 'vue';
import Avatar from '@/components/repo/Avatar.vue';
import InitiativeIcon from '@/components/repo/initiatives/InitiativeIcon.vue';
import {
    Dialog,
    DialogClose,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import {
    DropdownMenu,
    DropdownMenuCheckboxItem,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuLabel,
    DropdownMenuSeparator,
    DropdownMenuSub,
    DropdownMenuSubContent,
    DropdownMenuSubTrigger,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Input } from '@/components/ui/input';
import { ENTITY_COLOR, ENTITY_SWATCHES } from '@/lib/palette';

type Member = { id: number; name: string; email: string };
type Initiative = {
    id: number;
    name: string;
    slug: string;
    description: string | null;
    state: string | null;
    color: string | null;
    icon: string | null;
    start_date: string | null;
    target_date: string | null;
    completed_at: string | null;
    owner: { id: number; name: string; email: string } | null;
    parent_initiative_id: number | null;
    projects_count: number;
    total_issues: number;
    completed_issues: number;
    completion_percent: number;
};
type Filters = { state: string | null; owner: number | null };

const props = defineProps<{
    initiatives: Initiative[];
    states: Record<string, string>;
    members: Member[];
    filters: Filters;
}>();

const STATE_LABELS: Record<string, string> = {
    planned: 'Planificado',
    active: 'Activo',
    completed: 'Completado',
    canceled: 'Cancelado',
};
const STATE_ORDER = ['active', 'planned', 'completed', 'canceled'];

function fmtDate(iso: string | null): string {
    if (!iso) {
        return '';
    }

    return new Date(iso).toLocaleDateString('es-ES', {
        month: 'short',
        day: 'numeric',
    });
}

function isOverdue(target: string | null, completedAt: string | null) {
    if (!target || completedAt) {
        return false;
    }

    return new Date(target).getTime() < Date.now();
}

const ringR = 5;
const ringC = 2 * Math.PI * ringR;
function ringDashOffset(percent: number) {
    return ringC * (1 - Math.max(0, Math.min(100, percent)) / 100);
}
function ringStroke(percent: number, state: string | null) {
    if (state === 'canceled') {
        return '#a1a1aa';
    }

    if (state === 'completed' || percent >= 100) {
        return '#10b981';
    }

    if (percent > 0) {
        return '#f59e0b';
    }

    return '#a1a1aa';
}

// ---- URL filter helpers ----
type ParamPatch = {
    state?: string | null;
    owner?: number | null;
};
function applyParams(patch: ParamPatch) {
    const current: Record<string, string | null | number | undefined> = {
        state: props.filters.state ?? null,
        owner: props.filters.owner ?? null,
        ...patch,
    };
    const merged: Record<string, string> = {};

    for (const [k, v] of Object.entries(current)) {
        if (v === null || v === undefined || v === '') {
            continue;
        }

        merged[k] = String(v);
    }

    router.get('/initiatives', merged, {
        preserveState: false,
        replace: false,
    });
}
function setState(value: string | null) {
    applyParams({ state: value });
}
function setOwner(value: number | null) {
    applyParams({ owner: value });
}
function clearFilters() {
    applyParams({ state: null, owner: null });
}
const activeFilterCount = computed<number>(() => {
    let c = 0;

    if (props.filters.state) {
        c++;
    }

    if (props.filters.owner) {
        c++;
    }

    return c;
});

// ---- New initiative dialog ----
const newDialogOpen = ref<boolean>(false);
const newForm = ref<{
    name: string;
    description: string;
    state: string;
    owner_user_id: number | null;
    color: string;
    icon: string;
    start_date: string;
    target_date: string;
}>({
    name: '',
    description: '',
    state: 'planned',
    owner_user_id: null,
    color: ENTITY_COLOR,
    icon: '',
    start_date: '',
    target_date: '',
});
const newSubmitting = ref<boolean>(false);
const newError = ref<string | null>(null);

function openNew() {
    newForm.value = {
        name: '',
        description: '',
        state: 'planned',
        owner_user_id: null,
        color: ENTITY_COLOR,
        icon: '',
        start_date: '',
        target_date: '',
    };
    newError.value = null;
    newDialogOpen.value = true;
}

function submitNew() {
    if (!newForm.value.name.trim()) {
        newError.value = 'El nombre es obligatorio.';

        return;
    }

    newSubmitting.value = true;
    newError.value = null;
    const payload: Record<string, FormDataConvertible> = {
        name: newForm.value.name.trim(),
        state: newForm.value.state,
        color: newForm.value.color,
    };

    if (newForm.value.description.trim() !== '') {
        payload.description = newForm.value.description.trim();
    }

    if (newForm.value.icon.trim() !== '') {
        payload.icon = newForm.value.icon.trim();
    }

    if (newForm.value.owner_user_id !== null) {
        payload.owner_user_id = newForm.value.owner_user_id;
    }

    if (newForm.value.start_date !== '') {
        payload.start_date = newForm.value.start_date;
    }

    if (newForm.value.target_date !== '') {
        payload.target_date = newForm.value.target_date;
    }

    router.post('/initiatives', payload, {
        onSuccess: () => {
            newDialogOpen.value = false;
            newSubmitting.value = false;
        },
        onError: (errors) => {
            newSubmitting.value = false;
            const first = Object.values(errors)[0];
            newError.value =
                (first as string | undefined) ??
                'No se pudo crear el objetivo.';
        },
        onFinish: () => {
            newSubmitting.value = false;
        },
    });
}

const colorPalette = ENTITY_SWATCHES;
</script>

<template>
    <Head title="Objetivos" />

    <div class="flex h-full flex-1 flex-col overflow-hidden">
        <header
            class="flex shrink-0 items-center justify-between gap-3 border-b border-border px-4 py-2.5"
        >
            <div class="flex min-w-0 items-center gap-2">
                <h1 class="text-[13px] font-medium">Objetivos</h1>
            </div>
            <button
                type="button"
                class="rounded-md p-1.5 text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
                aria-label="Nuevo objetivo"
                title="Nuevo objetivo"
                @click="openNew"
            >
                <Plus class="size-3.5" />
            </button>
        </header>

        <div
            class="flex shrink-0 items-center justify-end gap-3 border-b border-border px-4"
        >
            <div class="flex items-center gap-1 py-2 text-muted-foreground">
                <DropdownMenu>
                    <DropdownMenuTrigger as-child>
                        <button
                            type="button"
                            :class="[
                                'flex items-center gap-1 rounded-md p-1.5 transition-colors hover:bg-accent hover:text-foreground',
                                activeFilterCount > 0 && 'text-foreground',
                            ]"
                            aria-label="Filtrar"
                            title="Filtrar"
                        >
                            <SlidersHorizontal class="size-3.5" />
                            <span
                                v-if="activeFilterCount > 0"
                                class="text-[11px] tabular-nums"
                                >{{ activeFilterCount }}</span
                            >
                        </button>
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="end" class="w-56">
                        <DropdownMenuLabel>Filtrar por</DropdownMenuLabel>
                        <DropdownMenuSeparator />
                        <DropdownMenuSub>
                            <DropdownMenuSubTrigger
                                >Estado</DropdownMenuSubTrigger
                            >
                            <DropdownMenuSubContent class="w-48">
                                <DropdownMenuCheckboxItem
                                    v-for="key in STATE_ORDER"
                                    :key="key"
                                    :model-value="props.filters.state === key"
                                    @select="
                                        (e) => {
                                            e.preventDefault();
                                            setState(
                                                props.filters.state === key
                                                    ? null
                                                    : key,
                                            );
                                        }
                                    "
                                >
                                    {{ STATE_LABELS[key] }}
                                </DropdownMenuCheckboxItem>
                            </DropdownMenuSubContent>
                        </DropdownMenuSub>
                        <DropdownMenuSub>
                            <DropdownMenuSubTrigger
                                >Responsable</DropdownMenuSubTrigger
                            >
                            <DropdownMenuSubContent
                                class="max-h-72 w-56 overflow-y-auto"
                            >
                                <DropdownMenuCheckboxItem
                                    v-for="m in members"
                                    :key="m.id"
                                    :model-value="props.filters.owner === m.id"
                                    @select="
                                        (e) => {
                                            e.preventDefault();
                                            setOwner(
                                                props.filters.owner === m.id
                                                    ? null
                                                    : m.id,
                                            );
                                        }
                                    "
                                >
                                    <span
                                        class="flex min-w-0 items-center gap-2"
                                    >
                                        <Avatar
                                            :name="m.name"
                                            :email="m.email"
                                            :size="14"
                                        />
                                        <span class="truncate">{{
                                            m.name
                                        }}</span>
                                    </span>
                                </DropdownMenuCheckboxItem>
                                <DropdownMenuItem
                                    v-if="!members.length"
                                    disabled
                                >
                                    Sin miembros
                                </DropdownMenuItem>
                            </DropdownMenuSubContent>
                        </DropdownMenuSub>
                        <DropdownMenuSeparator />
                        <DropdownMenuItem
                            :disabled="activeFilterCount === 0"
                            @select="clearFilters"
                        >
                            Quitar filtros
                        </DropdownMenuItem>
                    </DropdownMenuContent>
                </DropdownMenu>
            </div>
        </div>

        <div
            v-if="!initiatives.length"
            class="flex flex-1 items-center justify-center px-6 py-12 text-center"
        >
            <p class="text-sm text-muted-foreground">Aún no hay objetivos.</p>
        </div>

        <div v-else class="flex-1 overflow-y-auto">
            <div
                class="sticky top-0 z-10 grid grid-cols-[1fr_180px_110px_70px_80px] items-center gap-4 border-b border-border bg-background px-4 py-2 text-[11px] font-medium tracking-wide text-muted-foreground uppercase"
            >
                <span>Nombre</span>
                <span>Responsable</span>
                <span>Fecha objetivo</span>
                <span class="text-right">Proyectos</span>
                <span class="text-right">Progreso</span>
            </div>

            <ul class="divide-y divide-border">
                <li
                    v-for="initiative in initiatives"
                    :key="initiative.id"
                    class="group/row relative"
                >
                    <Link
                        :href="`/initiatives/${initiative.slug}`"
                        class="grid grid-cols-[1fr_180px_110px_70px_80px] items-center gap-4 px-4 py-2 hover:bg-accent/40"
                    >
                        <div class="flex min-w-0 items-center gap-2.5">
                            <InitiativeIcon
                                :icon="initiative.icon"
                                :color="initiative.color"
                                :size="18"
                            />
                            <span
                                class="truncate text-[13px] text-foreground"
                                >{{ initiative.name }}</span
                            >
                            <span
                                v-if="initiative.state"
                                class="shrink-0 rounded-full bg-muted px-1.5 py-0.5 text-[10px] tracking-wide text-muted-foreground uppercase"
                            >
                                {{
                                    STATE_LABELS[initiative.state] ??
                                    initiative.state
                                }}
                            </span>
                        </div>

                        <div
                            v-if="initiative.owner"
                            class="flex min-w-0 items-center gap-2 text-[12.5px]"
                        >
                            <Avatar
                                :name="initiative.owner.name"
                                :email="initiative.owner.email"
                                :size="18"
                            />
                            <span class="truncate text-foreground">{{
                                initiative.owner.name
                            }}</span>
                        </div>
                        <div
                            v-else
                            class="flex items-center gap-2 text-[12px] text-muted-foreground"
                        >
                            <span
                                class="flex size-[18px] items-center justify-center rounded-full border border-dashed border-border"
                            ></span>
                            <span>Sin responsable</span>
                        </div>

                        <span
                            v-if="initiative.target_date"
                            class="inline-flex items-center gap-1 text-[12px]"
                            :class="
                                isOverdue(
                                    initiative.target_date,
                                    initiative.completed_at,
                                )
                                    ? 'text-destructive'
                                    : 'text-muted-foreground'
                            "
                        >
                            <Calendar class="size-3.5" />
                            {{ fmtDate(initiative.target_date) }}
                        </span>
                        <span v-else class="text-[12px] text-muted-foreground"
                            >&mdash;</span
                        >

                        <span
                            class="text-right text-[12.5px] text-muted-foreground tabular-nums"
                        >
                            {{ initiative.projects_count }}
                        </span>

                        <div class="flex items-center justify-end gap-1.5">
                            <svg
                                width="14"
                                height="14"
                                viewBox="0 0 14 14"
                                fill="none"
                                class="shrink-0"
                                aria-hidden="true"
                            >
                                <circle
                                    cx="7"
                                    cy="7"
                                    r="5"
                                    stroke="#3f3f46"
                                    stroke-width="1.5"
                                    fill="none"
                                />
                                <circle
                                    cx="7"
                                    cy="7"
                                    r="5"
                                    fill="none"
                                    stroke-width="2"
                                    :stroke="
                                        ringStroke(
                                            initiative.completion_percent,
                                            initiative.state,
                                        )
                                    "
                                    :stroke-dasharray="`${ringC} ${ringC}`"
                                    :stroke-dashoffset="
                                        ringDashOffset(
                                            initiative.completion_percent,
                                        )
                                    "
                                    transform="rotate(-90 7 7)"
                                    stroke-linecap="butt"
                                />
                            </svg>
                            <span
                                class="text-[12px] text-foreground tabular-nums"
                                >{{ initiative.completion_percent }}%</span
                            >
                        </div>
                    </Link>
                </li>
            </ul>
        </div>

        <!-- New initiative dialog -->
        <Dialog v-model:open="newDialogOpen">
            <DialogContent class="sm:max-w-[520px]">
                <DialogHeader>
                    <DialogTitle>Nuevo objetivo</DialogTitle>
                    <DialogDescription>
                        Agrupa proyectos bajo una meta común del espacio de
                        trabajo.
                    </DialogDescription>
                </DialogHeader>
                <form class="space-y-4" @submit.prevent="submitNew">
                    <div class="space-y-1">
                        <label
                            class="text-[12px] font-medium text-foreground"
                            for="ni-name"
                            >Nombre</label
                        >
                        <Input
                            id="ni-name"
                            v-model="newForm.name"
                            type="text"
                            placeholder="p. ej., Lanzamiento de la app móvil"
                            class="h-8 text-[13px]"
                            autofocus
                        />
                    </div>
                    <div class="space-y-1">
                        <label
                            class="text-[12px] font-medium text-foreground"
                            for="ni-desc"
                            >Descripción</label
                        >
                        <textarea
                            id="ni-desc"
                            v-model="newForm.description"
                            rows="3"
                            class="w-full rounded-md border border-input bg-transparent px-3 py-2 text-[13px] outline-none placeholder:text-muted-foreground focus-visible:ring-2 focus-visible:ring-ring/50"
                            placeholder="¿Cuál es la meta? ¿Cómo sabremos que se ha cumplido?"
                        />
                    </div>
                    <div class="grid grid-cols-2 gap-3">
                        <div class="space-y-1">
                            <label
                                class="text-[12px] font-medium text-foreground"
                                for="ni-state"
                                >Estado</label
                            >
                            <select
                                id="ni-state"
                                v-model="newForm.state"
                                class="h-8 w-full rounded-md border border-input bg-transparent px-2 text-[13px] capitalize"
                            >
                                <option
                                    v-for="key in STATE_ORDER"
                                    :key="key"
                                    :value="key"
                                >
                                    {{ STATE_LABELS[key] }}
                                </option>
                            </select>
                        </div>
                        <div class="space-y-1">
                            <label
                                class="text-[12px] font-medium text-foreground"
                                for="ni-owner"
                                >Responsable</label
                            >
                            <select
                                id="ni-owner"
                                v-model="newForm.owner_user_id"
                                class="h-8 w-full rounded-md border border-input bg-transparent px-2 text-[13px]"
                            >
                                <option :value="null">Sin responsable</option>
                                <option
                                    v-for="m in members"
                                    :key="m.id"
                                    :value="m.id"
                                >
                                    {{ m.name }}
                                </option>
                            </select>
                        </div>
                    </div>
                    <div class="space-y-1">
                        <span class="text-[12px] font-medium text-foreground"
                            >Color</span
                        >
                        <div class="flex flex-wrap gap-1.5">
                            <button
                                v-for="c in colorPalette"
                                :key="c"
                                type="button"
                                :class="[
                                    'size-6 rounded-md border-2 transition-all',
                                    newForm.color === c
                                        ? 'border-foreground'
                                        : 'border-transparent',
                                ]"
                                :style="{ backgroundColor: c }"
                                @click="newForm.color = c"
                                :aria-label="c"
                            />
                        </div>
                    </div>
                    <div class="space-y-1">
                        <label
                            class="text-[12px] font-medium text-foreground"
                            for="ni-icon"
                            >Icono (emoji)</label
                        >
                        <Input
                            id="ni-icon"
                            v-model="newForm.icon"
                            type="text"
                            placeholder="p. ej., rocket, target, fire"
                            class="h-8 text-[13px]"
                        />
                    </div>
                    <div class="grid grid-cols-2 gap-3">
                        <div class="space-y-1">
                            <label
                                class="text-[12px] font-medium text-foreground"
                                for="ni-start"
                                >Fecha de inicio</label
                            >
                            <input
                                id="ni-start"
                                v-model="newForm.start_date"
                                type="date"
                                class="h-8 w-full rounded-md border border-input bg-transparent px-2 text-[13px]"
                            />
                        </div>
                        <div class="space-y-1">
                            <label
                                class="text-[12px] font-medium text-foreground"
                                for="ni-target"
                                >Fecha objetivo</label
                            >
                            <input
                                id="ni-target"
                                v-model="newForm.target_date"
                                type="date"
                                class="h-8 w-full rounded-md border border-input bg-transparent px-2 text-[13px]"
                            />
                        </div>
                    </div>
                    <p v-if="newError" class="text-[12px] text-destructive">
                        {{ newError }}
                    </p>
                    <DialogFooter>
                        <DialogClose
                            class="rounded-md px-3 py-1.5 text-[13px] text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
                        >
                            Cancelar
                        </DialogClose>
                        <button
                            type="submit"
                            :disabled="newSubmitting"
                            class="rounded-md bg-foreground px-3 py-1.5 text-[13px] font-medium text-background transition-opacity hover:opacity-90 disabled:opacity-50"
                        >
                            {{ newSubmitting ? 'Creando…' : 'Crear objetivo' }}
                        </button>
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>
    </div>
</template>
