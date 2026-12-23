<script setup lang="ts">
import { Head, Link, router } from '@inertiajs/vue3';
import { computed, ref, watch } from 'vue';
import Heading from '@/components/Heading.vue';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Separator } from '@/components/ui/separator';
import { ENTITY_COLOR } from '@/lib/palette';

type Workspace = {
    id: number;
    name: string;
    slug: string;
    color: string;
    logo_url: string | null;
    telegram: { enabled: boolean; chat_id: string | null } | null;
    current_role: string | null;
};

const props = defineProps<{ ws: Workspace | null }>();

const sidebarNavItems = [
    { title: 'General', href: '/workspace/settings' },
    { title: 'Miembros', href: '/workspace/members' },
    { title: 'GitHub', href: '/workspace/github' },
];

const name = ref<string>(props.ws?.name ?? '');
const color = ref<string>(props.ws?.color ?? ENTITY_COLOR);
const submitting = ref(false);
const errorMessage = ref<string | null>(null);
const successMessage = ref<string | null>(null);

const telegramEnabled = ref<boolean>(props.ws?.telegram?.enabled ?? false);
const telegramChatId = ref<string>(props.ws?.telegram?.chat_id ?? '');

watch(
    () => props.ws,
    (next) => {
        name.value = next?.name ?? '';
        color.value = next?.color ?? ENTITY_COLOR;
        telegramEnabled.value = next?.telegram?.enabled ?? false;
        telegramChatId.value = next?.telegram?.chat_id ?? '';
    },
);

const slug = computed(() => props.ws?.slug ?? '');
const canManage = computed(
    () =>
        props.ws?.current_role === 'owner' ||
        props.ws?.current_role === 'admin',
);

function save() {
    if (!props.ws || submitting.value) {
        return;
    }

    submitting.value = true;
    errorMessage.value = null;
    successMessage.value = null;
    router.patch(
        `/workspace/${props.ws.slug}`,
        { name: name.value, color: color.value },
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
    <Head title="Ajustes del espacio de trabajo" />

    <div class="px-4 py-6">
        <Heading
            title="Ajustes del espacio de trabajo"
            description="Gestiona tu espacio de trabajo y cómo lo ven tus compañeros."
        />

        <div class="flex flex-col lg:flex-row lg:space-x-12">
            <aside class="w-full max-w-xl lg:w-48">
                <nav
                    class="flex flex-col space-y-1"
                    aria-label="Ajustes del espacio de trabajo"
                >
                    <Link
                        v-for="item in sidebarNavItems"
                        :key="item.href"
                        :href="item.href"
                        class="rounded-md px-3 py-2 text-[13px] font-medium transition-colors"
                        :class="
                            item.href === '/workspace/settings'
                                ? 'bg-muted text-foreground'
                                : 'text-muted-foreground hover:bg-muted/60 hover:text-foreground'
                        "
                    >
                        {{ item.title }}
                    </Link>
                </nav>
            </aside>

            <Separator class="my-6 lg:hidden" />

            <div class="flex-1 md:max-w-2xl">
                <section class="max-w-xl space-y-12">
                    <div v-if="!ws" class="text-sm text-muted-foreground">
                        No hay ningún espacio de trabajo activo.
                    </div>
                    <div v-else class="flex flex-col space-y-6">
                        <Heading
                            variant="small"
                            title="General"
                            description="Nombre e identidad del espacio de trabajo."
                        />
                        <form class="space-y-6" @submit.prevent="save">
                            <div class="grid gap-2">
                                <Label for="ws-name"
                                    >Nombre del espacio de trabajo</Label
                                >
                                <Input
                                    id="ws-name"
                                    v-model="name"
                                    name="name"
                                    required
                                    maxlength="60"
                                    autocomplete="organization"
                                />
                            </div>

                            <div class="grid gap-2">
                                <Label for="ws-slug">Slug de la URL</Label>
                                <Input
                                    id="ws-slug"
                                    :model-value="slug"
                                    name="slug"
                                    readonly
                                    class="font-mono text-[12.5px] text-muted-foreground"
                                />
                                <p class="text-[12px] text-muted-foreground">
                                    El slug aparece en las URL y no se puede
                                    cambiar.
                                </p>
                            </div>

                            <div class="grid gap-2">
                                <Label for="ws-color">Color de acento</Label>
                                <div class="flex items-center gap-3">
                                    <input
                                        id="ws-color"
                                        v-model="color"
                                        type="color"
                                        class="h-9 w-12 cursor-pointer rounded-md border border-input bg-transparent"
                                    />
                                    <Input
                                        :model-value="color"
                                        @update:model-value="
                                            color = String($event)
                                        "
                                        name="color"
                                        maxlength="9"
                                        class="font-mono text-[12.5px]"
                                    />
                                </div>
                            </div>

                            <p
                                v-if="errorMessage"
                                class="text-[12.5px] text-destructive"
                            >
                                {{ errorMessage }}
                            </p>
                            <p
                                v-if="successMessage"
                                class="text-[12.5px] text-green-600"
                            >
                                {{ successMessage }}
                            </p>

                            <div class="flex items-center gap-4">
                                <Button :disabled="submitting" type="submit"
                                    >Guardar</Button
                                >
                            </div>
                        </form>

                        <Separator />

                        <Heading
                            variant="small"
                            title="Logo"
                            description="Una imagen pequeña que sustituye a la inicial del espacio de trabajo."
                        />
                        <div class="grid gap-2">
                            <input
                                type="file"
                                accept="image/*"
                                disabled
                                class="block w-full rounded-md border border-input bg-transparent px-3 py-2 text-[12.5px] text-muted-foreground file:mr-3 file:rounded-md file:border-0 file:bg-muted file:px-3 file:py-1 file:text-[12.5px] file:text-muted-foreground"
                            />
                            <p class="text-[12px] text-muted-foreground">
                                La subida de archivos aún no está disponible.
                                Próximamente.
                            </p>
                        </div>

                        <template v-if="canManage">
                            <Separator />

                            <Heading
                                variant="small"
                                title="Telegram"
                                description="Publicación de la actividad del espacio de trabajo en Telegram."
                            />
                            <div class="space-y-6">
                                <div class="grid gap-2">
                                    <div class="flex items-center gap-3">
                                        <input
                                            id="tg-enabled"
                                            v-model="telegramEnabled"
                                            type="checkbox"
                                            class="h-4 w-4 cursor-pointer rounded border border-input accent-primary"
                                        />
                                        <Label
                                            for="tg-enabled"
                                            class="cursor-pointer"
                                        >
                                            Enviar la actividad de este espacio
                                            de trabajo a Telegram
                                        </Label>
                                    </div>
                                    <p
                                        class="text-[12px] text-muted-foreground"
                                    >
                                        Si está desactivado, la actividad de
                                        este espacio de trabajo no se publica en
                                        el canal de Telegram.
                                    </p>
                                </div>

                                <div class="grid gap-2">
                                    <Label for="tg-chat-id">ID del chat</Label>
                                    <Input
                                        id="tg-chat-id"
                                        v-model="telegramChatId"
                                        name="telegram_chat_id"
                                        placeholder="–100123456789"
                                        class="font-mono text-[12.5px]"
                                    />
                                    <p
                                        class="text-[12px] text-muted-foreground"
                                    >
                                        Déjalo vacío para usar el canal por
                                        defecto.
                                    </p>
                                </div>

                                <div class="flex items-center gap-4">
                                    <Button
                                        type="button"
                                        @click="
                                            router.patch(
                                                `/workspace/${ws!.slug}`,
                                                {
                                                    telegram_enabled:
                                                        telegramEnabled,
                                                    telegram_chat_id:
                                                        telegramChatId,
                                                },
                                                { preserveScroll: true },
                                            )
                                        "
                                    >
                                        Guardar
                                    </Button>
                                </div>
                            </div>
                        </template>

                        <Separator />

                        <Heading
                            variant="small"
                            title="Zona de peligro"
                            description="Acciones irreversibles para este espacio de trabajo."
                        />
                        <div
                            class="rounded-md border border-destructive/30 bg-destructive/5 p-4"
                        >
                            <div
                                class="flex items-center justify-between gap-4"
                            >
                                <div>
                                    <p class="text-[13px] font-medium">
                                        Eliminar espacio de trabajo
                                    </p>
                                    <p
                                        class="text-[12px] text-muted-foreground"
                                    >
                                        Elimina de forma permanente el espacio
                                        de trabajo y todos sus datos.
                                    </p>
                                </div>
                                <Button variant="destructive" disabled
                                    >Eliminar</Button
                                >
                            </div>
                        </div>
                    </div>
                </section>
            </div>
        </div>
    </div>
</template>
