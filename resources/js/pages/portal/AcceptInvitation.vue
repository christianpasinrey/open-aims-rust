<script setup lang="ts">
import { Head, useForm } from '@inertiajs/vue3';
import InputError from '@/components/InputError.vue';
import PasswordInput from '@/components/PasswordInput.vue';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Spinner } from '@/components/ui/spinner';

defineOptions({
    layout: {
        title: 'Crea tu acceso al portal',
        description: 'Con él podrás seguir tus proyectos y comentar las tareas',
    },
});

const props = defineProps<{
    token: string;
    email: string;
    client_name: string;
}>();

const form = useForm({ name: '', password: '', password_confirmation: '' });

function submit(): void {
    form.post(`/portal/invitacion/${props.token}`, {
        onFinish: () => form.reset('password', 'password_confirmation'),
    });
}
</script>

<template>
    <Head title="Acceso al portal" />

    <form class="flex flex-col gap-5" @submit.prevent="submit">
        <p class="text-center text-[13.5px] text-muted-foreground">
            Acceso para
            <strong class="text-foreground">{{ client_name }}</strong>
        </p>

        <div class="grid gap-2">
            <Label for="email">Correo electrónico</Label>
            <Input id="email" :model-value="email" type="email" disabled />
            <InputError
                :message="(form.errors as Record<string, string>).email"
            />
        </div>

        <div class="grid gap-2">
            <Label for="name">Nombre y apellidos</Label>
            <Input
                id="name"
                v-model="form.name"
                required
                autofocus
                autocomplete="name"
            />
            <InputError :message="form.errors.name" />
        </div>

        <div class="grid gap-2">
            <Label for="password">Contraseña</Label>
            <PasswordInput
                id="password"
                v-model="form.password"
                required
                autocomplete="new-password"
            />
            <InputError :message="form.errors.password" />
        </div>

        <div class="grid gap-2">
            <Label for="password_confirmation">Repite la contraseña</Label>
            <PasswordInput
                id="password_confirmation"
                v-model="form.password_confirmation"
                required
                autocomplete="new-password"
            />
        </div>

        <Button type="submit" class="w-full" :disabled="form.processing">
            <Spinner v-if="form.processing" />
            Crear acceso
        </Button>
    </form>
</template>
