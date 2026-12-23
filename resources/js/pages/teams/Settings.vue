<script setup lang="ts">
import { Head, Link, router } from '@inertiajs/vue3';
import { ref, watch } from 'vue';
import Heading from '@/components/Heading.vue';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Separator } from '@/components/ui/separator';
import { useWorkspaceRole } from '@/composables/useWorkspaceRole';
import { ENTITY_COLOR } from '@/lib/palette';

type Team = {
    id: number;
    name: string;
    key: string;
    icon: string | null;
    color: string | null;
    description: string | null;
    private: boolean;
    github_repo_full_name: string | null;
    sprint_length_weeks: number;
    sprint_start_weekday: number;
};

const props = defineProps<{ team: Team }>();
const { isAdmin } = useWorkspaceRole();

const name = ref<string>(props.team.name);
const color = ref<string>(props.team.color ?? ENTITY_COLOR);
const icon = ref<string>(props.team.icon ?? '');
const description = ref<string>(props.team.description ?? '');
const githubRepo = ref<string>(props.team.github_repo_full_name ?? '');
const sprintWeeks = ref<number>(props.team.sprint_length_weeks ?? 2);
const sprintWeekday = ref<number>(props.team.sprint_start_weekday ?? 1);
const WEEKDAYS = [
    'lunes',
    'martes',
    'miércoles',
    'jueves',
    'viernes',
    'sábado',
    'domingo',
];
const submitting = ref(false);
const errorMessage = ref<string | null>(null);
const successMessage = ref<string | null>(null);

watch(
    () => props.team,
    (next) => {
        name.value = next.name;
        color.value = next.color ?? ENTITY_COLOR;
        icon.value = next.icon ?? '';
        description.value = next.description ?? '';
        githubRepo.value = next.github_repo_full_name ?? '';
        sprintWeeks.value = next.sprint_length_weeks ?? 2;
        sprintWeekday.value = next.sprint_start_weekday ?? 1;
    },
);

function save() {
    if (submitting.value) {
        return;
    }

    submitting.value = true;
    errorMessage.value = null;
    successMessage.value = null;
    router.patch(
        `/teams/${props.team.key}`,
        {
            name: name.value,
            color: color.value,
            icon: icon.value || null,
            description: description.value || null,
            github_repo_full_name: githubRepo.value.trim() || null,
            sprint_length_weeks: sprintWeeks.value,
            sprint_start_weekday: sprintWeekday.value,
        },
        {
            preserveScroll: true,
            onFinish: () => {
                submitting.value = false;
            },
            onSuccess: () => {
                successMessage.value = 'Guardado.';
            },
            onError: (errors) => {
                errorMessage.value =
                    Object.values(errors)[0] ?? 'No se ha podido guardar.';
            },
        },
    );
}
</script>

<template>
    <Head :title="`${team.name} · Ajustes`" />

    <div class="flex h-full flex-1 flex-col overflow-hidden">
        <header
            class="flex shrink-0 items-center gap-3 border-b border-border px-5 py-3"
        >
            <span
                class="flex size-6 items-center justify-center rounded-md text-[10px] font-semibold text-white uppercase"
                :style="{ backgroundColor: team.color || ENTITY_COLOR }"
            >
                {{ team.key.charAt(0) }}
            </span>
            <h1 class="text-[13px] font-medium">{{ team.name }}</h1>
            <span class="text-[12px] text-muted-foreground uppercase"
                >Ajustes</span
            >
            <Link
                :href="`/teams/${team.key}/labels`"
                class="ml-auto rounded-md px-2.5 py-1 text-[12.5px] text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
            >
                Etiquetas
            </Link>
            <Link
                :href="`/teams/${team.key}/members`"
                class="rounded-md px-2.5 py-1 text-[12.5px] text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
            >
                Miembros
            </Link>
        </header>

        <div class="flex-1 overflow-y-auto px-6 py-6">
            <div class="mx-auto max-w-xl space-y-10">
                <Heading
                    variant="small"
                    title="General"
                    description="Nombre, clave, color e icono."
                />
                <form
                    class="space-y-6"
                    :inert="!isAdmin"
                    @submit.prevent="save"
                >
                    <div class="grid gap-2">
                        <Label for="t-name">Nombre del equipo</Label>
                        <Input
                            id="t-name"
                            v-model="name"
                            required
                            maxlength="80"
                        />
                    </div>

                    <div class="grid gap-2">
                        <Label for="t-key">Clave del equipo</Label>
                        <Input
                            id="t-key"
                            :model-value="team.key"
                            readonly
                            class="font-mono text-[12.5px] text-muted-foreground"
                        />
                        <p class="text-[12px] text-muted-foreground">
                            Los identificadores de las tareas usan esta clave
                            (p. ej.
                            <span class="font-mono">{{ team.key }}-123</span>);
                            no se puede cambiar.
                        </p>
                    </div>

                    <div class="grid gap-2">
                        <Label for="t-color">Color</Label>
                        <div class="flex items-center gap-3">
                            <input
                                id="t-color"
                                v-model="color"
                                type="color"
                                class="h-9 w-12 cursor-pointer rounded-md border border-input bg-transparent"
                            />
                            <Input
                                :model-value="color"
                                @update:model-value="color = String($event)"
                                maxlength="9"
                                class="font-mono text-[12.5px]"
                            />
                        </div>
                    </div>

                    <div class="grid gap-2">
                        <Label for="t-icon">Icono</Label>
                        <Input
                            id="t-icon"
                            v-model="icon"
                            placeholder="emoji o código corto"
                            maxlength="32"
                        />
                        <p class="text-[12px] text-muted-foreground">
                            Emoji opcional que se muestra junto al equipo en
                            algunas pantallas.
                        </p>
                    </div>

                    <div class="grid gap-2">
                        <Label for="t-desc">Descripción</Label>
                        <textarea
                            id="t-desc"
                            v-model="description"
                            rows="3"
                            maxlength="500"
                            class="w-full rounded-md border border-input bg-transparent px-3 py-2 text-[13px] outline-none focus-visible:border-ring"
                        />
                    </div>

                    <div class="grid gap-2">
                        <Label for="t-repo">Repositorio de GitHub</Label>
                        <Input
                            id="t-repo"
                            v-model="githubRepo"
                            placeholder="propietario/repo"
                            maxlength="200"
                            class="font-mono text-[12.5px]"
                        />
                        <p class="text-[12px] text-muted-foreground">
                            Las ramas y PR de este repositorio se vinculan a las
                            tareas de este equipo. Usa el formato
                            <span class="font-mono">propietario/repo</span> (p.
                            ej. <span class="font-mono">acme/web</span>). Déjalo
                            vacío para desactivar la vinculación.
                        </p>
                    </div>

                    <fieldset class="grid gap-2">
                        <legend class="text-sm font-medium">Sprints</legend>
                        <div
                            class="flex flex-wrap items-center gap-2 text-[13px]"
                        >
                            <span>Duran</span>
                            <select
                                v-model.number="sprintWeeks"
                                aria-label="Duración del sprint"
                                class="rounded-md border border-input px-2 py-1"
                            >
                                <option v-for="w in 8" :key="w" :value="w">
                                    {{ w }} {{ w === 1 ? 'semana' : 'semanas' }}
                                </option>
                            </select>
                            <span>y empiezan en</span>
                            <select
                                v-model.number="sprintWeekday"
                                aria-label="Día de inicio del sprint"
                                class="rounded-md border border-input px-2 py-1"
                            >
                                <option
                                    v-for="(d, i) in WEEKDAYS"
                                    :key="d"
                                    :value="i + 1"
                                >
                                    {{ d }}
                                </option>
                            </select>
                        </div>
                        <p class="text-[12px] text-muted-foreground">
                            «Nuevo sprint» usa esta cadencia. Al cerrar un
                            sprint, lo no terminado pasa al siguiente o vuelve
                            al backlog.
                        </p>
                    </fieldset>

                    <p
                        v-if="errorMessage"
                        class="text-[12.5px] text-destructive"
                    >
                        {{ errorMessage }}
                    </p>
                    <p v-if="successMessage" class="text-[12.5px] text-success">
                        {{ successMessage }}
                    </p>

                    <div v-if="isAdmin" class="flex items-center gap-4">
                        <Button :disabled="submitting" type="submit"
                            >Guardar</Button
                        >
                    </div>
                    <p v-else class="text-[12.5px] text-muted-foreground">
                        Solo los administradores pueden cambiar los ajustes del
                        equipo.
                    </p>
                </form>

                <Separator />

                <Heading
                    variant="small"
                    title="Zona de peligro"
                    description="Acciones irreversibles para este equipo."
                />
                <div
                    class="rounded-md border border-destructive/30 bg-destructive/5 p-4"
                >
                    <div class="flex items-center justify-between gap-4">
                        <div>
                            <p class="text-[13px] font-medium">
                                Archivar equipo
                            </p>
                            <p class="text-[12px] text-muted-foreground">
                                Oculta el equipo de la barra lateral y de la
                                búsqueda.
                            </p>
                        </div>
                        <Button variant="destructive" disabled>Archivar</Button>
                    </div>
                </div>
            </div>
        </div>
    </div>
</template>
