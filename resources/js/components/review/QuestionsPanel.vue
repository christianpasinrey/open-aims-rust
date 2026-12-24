<script setup lang="ts">
import { router } from '@inertiajs/vue3';
import { Bot, Check, MessageCircleQuestion } from 'lucide-vue-next';
import { computed, reactive, ref } from 'vue';
import { Button } from '@/components/ui/button';

export type Question = {
    id: number;
    position: number;
    text: string;
    options: string[];
    asked_by: string | null;
    asked_at: string | null;
    answer: string | null;
    answered_by: string | null;
    answered_at: string | null;
};

const props = withDefaults(
    defineProps<{
        questions: Question[];
        canAnswer?: boolean;
        // Inside "Para decidir" the issue header is already above.
        bare?: boolean;
    }>(),
    { canAnswer: true, bare: false },
);

const drafts = reactive<Record<number, string>>({});
const editing = ref<number | null>(null);
const sending = ref<number | null>(null);

const open = computed(() => props.questions.filter((q) => !q.answered_at));
const answered = computed(() => props.questions.filter((q) => q.answered_at));

function send(q: Question) {
    const answer = (drafts[q.id] ?? '').trim();

    if (!answer) {
        return;
    }

    sending.value = q.id;
    router.post(
        `/questions/${q.id}/answer`,
        { answer },
        {
            preserveScroll: true,
            onSuccess: () => {
                delete drafts[q.id];
                editing.value = null;
            },
            onFinish: () => (sending.value = null),
        },
    );
}

function edit(q: Question) {
    drafts[q.id] = q.answer ?? '';
    editing.value = q.id;
}
</script>

<template>
    <section
        :class="bare ? '' : 'mt-6 rounded-xl border border-brand/40 p-4'"
        data-test="questions-panel"
    >
        <div v-if="!bare" class="mb-3 flex flex-wrap items-center gap-2">
            <MessageCircleQuestion class="size-4 text-brand" />
            <h3
                class="text-[12px] font-medium tracking-wide text-muted-foreground uppercase"
            >
                Preguntas
            </h3>
            <span class="text-[12px] text-muted-foreground">
                {{
                    open.length
                        ? `${open.length} sin responder`
                        : 'todas respondidas'
                }}
                <template v-if="questions[0]?.asked_by">
                    · de {{ questions[0].asked_by }}</template
                >
            </span>
        </div>

        <ol class="space-y-3">
            <li
                v-for="q in open"
                :key="q.id"
                class="rounded-lg border border-border bg-card p-3"
                :data-test="`question-${q.id}`"
            >
                <p class="text-[14px] whitespace-pre-line">
                    <span class="mr-1 text-muted-foreground tabular-nums"
                        >{{ q.position }}.</span
                    >{{ q.text }}
                </p>
                <template v-if="canAnswer">
                    <div
                        v-if="q.options.length"
                        class="mt-2 flex flex-wrap gap-1.5"
                    >
                        <button
                            v-for="o in q.options"
                            :key="o"
                            type="button"
                            class="min-h-9 rounded-full border px-3 text-[13px]"
                            :class="
                                drafts[q.id] === o
                                    ? 'border-brand bg-brand/10 font-medium'
                                    : 'border-border hover:bg-accent'
                            "
                            @click="drafts[q.id] = o"
                        >
                            {{ o }}
                        </button>
                    </div>
                    <form
                        class="mt-2 flex flex-col gap-2 sm:flex-row sm:items-end"
                        @submit.prevent="send(q)"
                    >
                        <textarea
                            v-model="drafts[q.id]"
                            rows="2"
                            class="min-w-0 flex-1 rounded-md border border-input bg-background px-3 py-2 text-[14px]"
                            placeholder="Tu respuesta…"
                            @keydown.meta.enter.prevent="send(q)"
                            @keydown.ctrl.enter.prevent="send(q)"
                        />
                        <Button
                            type="submit"
                            class="h-10"
                            :disabled="
                                !drafts[q.id]?.trim() || sending === q.id
                            "
                            >Responder</Button
                        >
                    </form>
                </template>
            </li>
        </ol>

        <details
            v-if="answered.length"
            :open="!open.length && !bare"
            class="mt-3"
        >
            <summary
                class="cursor-pointer text-[13px] text-muted-foreground select-none"
            >
                Respondidas ({{ answered.length }})
            </summary>
            <ol class="mt-2 space-y-2">
                <li
                    v-for="q in answered"
                    :key="q.id"
                    class="rounded-lg border border-border p-3 text-[13.5px]"
                >
                    <p class="whitespace-pre-line text-muted-foreground">
                        {{ q.position }}. {{ q.text }}
                    </p>
                    <form
                        v-if="editing === q.id"
                        class="mt-2 flex flex-col gap-2 sm:flex-row sm:items-end"
                        @submit.prevent="send(q)"
                    >
                        <textarea
                            v-model="drafts[q.id]"
                            rows="2"
                            class="min-w-0 flex-1 rounded-md border border-input bg-background px-3 py-2 text-[14px]"
                        />
                        <Button type="submit" class="h-10">Guardar</Button>
                    </form>
                    <p v-else class="mt-1 flex items-start gap-1.5">
                        <Check class="mt-0.5 size-4 shrink-0 text-success" />
                        <span class="whitespace-pre-line">{{ q.answer }}</span>
                        <span
                            class="ml-auto shrink-0 text-[12px] text-muted-foreground"
                        >
                            {{ q.answered_by }}
                            <button
                                v-if="canAnswer"
                                type="button"
                                class="ml-1 hover:underline"
                                @click="edit(q)"
                            >
                                cambiar
                            </button>
                        </span>
                    </p>
                </li>
            </ol>
        </details>

        <p
            v-if="!bare && open.length"
            class="mt-3 flex items-center gap-1.5 text-[12px] text-muted-foreground"
        >
            <Bot class="size-3.5" /> Al responder la última, las respuestas
            vuelven a la tarea como comentario y el agente la retoma.
        </p>
    </section>
</template>
