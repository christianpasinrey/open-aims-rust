<script setup lang="ts">
import { Link, useForm } from '@inertiajs/vue3';
import { Bot, Lightbulb } from 'lucide-vue-next';
import { ref } from 'vue';
import { Button } from '@/components/ui/button';

export type Idea = {
    identifier: string;
    title: string;
    why: string;
    suggested: 'tarea' | 'historia';
    project: string | null;
    proposed_by: string | null;
    proposed_by_agent: boolean;
};

defineProps<{ ideas: Idea[]; canDecide: boolean }>();

const discarding = ref<string | null>(null);
const form = useForm<{ decision: string; reason: string }>({
    decision: '',
    reason: '',
});

function decide(idea: Idea, decision: 'tarea' | 'historia' | 'descartar') {
    form.decision = decision;

    if (decision !== 'descartar') {
        form.reason = '';
    }

    form.post(`/ideas/${idea.identifier}/decide`, {
        preserveScroll: true,
        onSuccess: () => {
            discarding.value = null;
            form.reset();
        },
    });
}

function startDiscard(idea: Idea) {
    discarding.value = idea.identifier;
    form.reason = '';
}
</script>

<template>
    <section class="space-y-2" data-test="ideas">
        <h2 class="flex items-center gap-2 text-[13px] font-medium">
            <Lightbulb class="size-4" /> Ideas propuestas
        </h2>
        <p class="text-[12.5px] text-muted-foreground">
            Si entra como tarea, va a Pendiente; si entra como historia de
            usuario, al backlog.
        </p>
        <article
            v-for="idea in ideas"
            :key="idea.identifier"
            class="rounded-xl border border-border p-3"
            :data-test="`idea-${idea.identifier}`"
        >
            <Link
                :href="`/issues/${idea.identifier}`"
                class="block min-w-0 hover:underline"
            >
                <span class="block text-[14px] font-medium">{{
                    idea.title
                }}</span>
                <span
                    class="flex flex-wrap items-center gap-x-1.5 text-[12.5px] text-muted-foreground"
                >
                    <Bot v-if="idea.proposed_by_agent" class="size-3.5" />
                    {{ idea.identifier }}, de
                    {{ idea.proposed_by ?? 'alguien' }}
                    <template v-if="idea.project"
                        >para {{ idea.project }}</template
                    >
                </span>
            </Link>
            <p
                class="mt-2 line-clamp-6 max-w-prose text-[13.5px] whitespace-pre-line"
            >
                {{ idea.why }}
            </p>

            <div v-if="canDecide" class="mt-3">
                <div
                    v-if="discarding !== idea.identifier"
                    class="flex flex-wrap items-center gap-2"
                >
                    <Button
                        size="sm"
                        :variant="
                            idea.suggested === 'tarea' ? 'default' : 'outline'
                        "
                        :disabled="form.processing"
                        @click="decide(idea, 'tarea')"
                        >Aceptar como tarea</Button
                    >
                    <Button
                        size="sm"
                        :variant="
                            idea.suggested === 'historia'
                                ? 'default'
                                : 'outline'
                        "
                        :disabled="form.processing"
                        @click="decide(idea, 'historia')"
                        >Aceptar como historia</Button
                    >
                    <Button
                        size="sm"
                        variant="ghost"
                        :disabled="form.processing"
                        @click="startDiscard(idea)"
                        >Descartar</Button
                    >
                    <span class="text-[12px] text-muted-foreground"
                        >El agente la ve como
                        {{
                            idea.suggested === 'historia'
                                ? 'historia de usuario'
                                : 'tarea'
                        }}.</span
                    >
                </div>
                <form
                    v-else
                    class="space-y-2"
                    @submit.prevent="decide(idea, 'descartar')"
                >
                    <label
                        :for="`reason-${idea.identifier}`"
                        class="block text-[12.5px] text-muted-foreground"
                        >Por qué no (opcional; el agente lo lee para no volver a
                        proponerla)</label
                    >
                    <textarea
                        :id="`reason-${idea.identifier}`"
                        v-model="form.reason"
                        rows="2"
                        class="w-full max-w-prose rounded-md border border-input bg-background px-3 py-2 text-[13.5px]"
                    />
                    <div class="flex gap-2">
                        <Button
                            size="sm"
                            type="submit"
                            variant="destructive"
                            :disabled="form.processing"
                            >Descartar idea</Button
                        >
                        <Button
                            size="sm"
                            type="button"
                            variant="ghost"
                            @click="discarding = null"
                            >Cancelar</Button
                        >
                    </div>
                </form>
            </div>
        </article>
    </section>
</template>
