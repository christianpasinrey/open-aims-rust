<script setup lang="ts">
import { Head, Link, useForm } from '@inertiajs/vue3';
import { ArrowLeft, ExternalLink } from 'lucide-vue-next';
import { ref } from 'vue';
import ProgressBar from '@/components/portal/ProgressBar.vue';
import type { Group, Progress, TaskSummary } from '@/components/portal/types';
import MarkdownContent from '@/components/repo/MarkdownContent.vue';
import StatusIcon from '@/components/repo/StatusIcon.vue';
import MediaGallery from '@/components/review/MediaGallery.vue';
import type { EvidenceMedia } from '@/components/review/types';
import { safeHref } from '@/lib/safeHref';
import { longDate, relativeTime } from '@/lib/utils';

type PortalComment = {
    id: number;
    body: string;
    author: string;
    is_mine: boolean;
    from_client: boolean;
    created_at: string | null;
};

type PortalDelivery = {
    id: number;
    summary: string;
    preview_url: string | null;
    submitted_at: string | null;
    media: EvidenceMedia[];
    client_verdict: 'approved' | 'changes' | null;
    client_note: string | null;
};

const props = defineProps<{
    task: {
        identifier: string;
        title: string;
        description: string | null;
        state: { name: string; type: string; color: string } | null;
        epic: { identifier: string; title: string } | null;
        project: { slug: string; name: string } | null;
    };
    comments: PortalComment[];
    deliveries: PortalDelivery[];
    group:
        | (Group & {
              children: Array<TaskSummary & { progress: Progress | null }>;
          })
        | null;
}>();

const verdictFor = ref<number | null>(null);
const verdictForm = useForm<{ verdict: 'approved' | 'changes'; note: string }>({
    verdict: 'approved',
    note: '',
});

function sendVerdict(d: PortalDelivery, verdict: 'approved' | 'changes'): void {
    verdictForm.verdict = verdict;

    if (verdict === 'changes' && verdictFor.value !== d.id) {
        verdictFor.value = d.id;

        return;
    }

    verdictForm.post(
        `/portal/tareas/${props.task.identifier}/entregas/${d.id}/veredicto`,
        {
            preserveScroll: true,
            onSuccess: () => {
                verdictFor.value = null;
                verdictForm.reset();
            },
        },
    );
}

const form = useForm({ body: '' });

function submit(): void {
    form.post(`/portal/tareas/${props.task.identifier}/comentarios`, {
        preserveScroll: true,
        onSuccess: () => form.reset('body'),
    });
}
</script>

<template>
    <Head :title="task.title" />

    <Link
        v-if="task.project"
        :href="`/portal/proyectos/${task.project.slug}`"
        class="inline-flex items-center gap-1 text-[12.5px] text-muted-foreground hover:text-foreground"
    >
        <ArrowLeft class="size-3.5" /> {{ task.project.name }}
    </Link>

    <div
        class="mt-2 flex items-center gap-2 text-[12.5px] text-muted-foreground"
    >
        <span class="font-mono">{{ task.identifier }}</span>
        <template v-if="task.epic">
            <span>·</span>
            <Link
                :href="`/portal/tareas/${task.epic.identifier}`"
                class="hover:text-foreground"
                >{{ task.epic.title }}</Link
            >
        </template>
    </div>
    <h1 class="mt-1 text-xl font-semibold">{{ task.title }}</h1>
    <div
        v-if="task.state && !group"
        class="mt-2 inline-flex items-center gap-1.5 rounded-md border border-border px-2 py-0.5 text-[12.5px]"
    >
        <StatusIcon :type="task.state.type" :color="task.state.color" />
        {{ task.state.name }}
    </div>

    <template v-if="group">
        <p v-if="group.delivery" class="mt-3 text-[14px]">
            {{
                group.delivery.done
                    ? 'Terminado el'
                    : 'Entrega prevista para el'
            }}
            {{ longDate(group.delivery.date) }}
        </p>
        <ProgressBar
            :progress="group.progress"
            :label="`Progreso de ${task.title}`"
            class="mt-4"
            large
        />
    </template>

    <div v-if="task.description" class="mt-6">
        <MarkdownContent :source="task.description" />
    </div>

    <ul
        v-if="group?.children.length"
        class="mt-6 divide-y divide-border rounded-lg border border-border bg-card"
    >
        <li v-for="c in group.children" :key="c.identifier">
            <Link
                :href="`/portal/tareas/${c.identifier}`"
                class="flex items-center gap-2.5 px-4 py-2.5 text-[13.5px] hover:bg-accent"
            >
                <StatusIcon
                    v-if="!c.progress"
                    :type="c.state?.type"
                    :color="c.state?.color"
                    class="shrink-0"
                />
                <span class="min-w-0 flex-1">{{ c.title }}</span>
                <span class="shrink-0 text-[12.5px] text-muted-foreground">{{
                    c.progress ? `${c.progress.percent} %` : c.state?.name
                }}</span>
            </Link>
        </li>
    </ul>

    <section v-if="deliveries.length" class="mt-8 space-y-4">
        <h2
            class="text-[12px] font-medium tracking-wide text-muted-foreground uppercase"
        >
            Para que lo veas
        </h2>
        <article
            v-for="d in deliveries"
            :key="d.id"
            class="space-y-3 rounded-xl border border-border p-4"
            :data-test="`portal-delivery-${d.id}`"
        >
            <p class="text-[14px] leading-relaxed whitespace-pre-line">
                {{ d.summary }}
            </p>
            <a
                v-if="safeHref(d.preview_url)"
                :href="safeHref(d.preview_url)"
                target="_blank"
                rel="noopener noreferrer"
                class="inline-flex min-h-10 items-center gap-1.5 rounded-lg border border-border px-3 text-[13px] font-medium hover:bg-accent"
            >
                <ExternalLink class="size-3.5" /> Probarlo
            </a>
            <MediaGallery :media="d.media" />
            <p
                v-if="d.client_verdict"
                class="text-[13px]"
                :class="
                    d.client_verdict === 'approved'
                        ? 'text-success'
                        : 'text-destructive'
                "
            >
                {{
                    d.client_verdict === 'approved'
                        ? 'Te pareció bien.'
                        : 'Pediste cambios.'
                }}
                {{ d.client_note }}
            </p>
            <div v-else class="space-y-2">
                <textarea
                    v-if="verdictFor === d.id"
                    v-model="verdictForm.note"
                    rows="3"
                    class="w-full rounded-md border border-input bg-background px-3 py-2 text-[14px]"
                    placeholder="¿Qué cambiarías?"
                />
                <div class="flex flex-wrap gap-2">
                    <button
                        type="button"
                        class="min-h-10 rounded-lg bg-success px-4 text-[13.5px] font-medium text-white disabled:opacity-50"
                        :disabled="verdictForm.processing"
                        @click="sendVerdict(d, 'approved')"
                    >
                        Me parece bien
                    </button>
                    <button
                        type="button"
                        class="min-h-10 rounded-lg border border-border px-4 text-[13.5px] font-medium disabled:opacity-50"
                        :disabled="verdictForm.processing"
                        @click="sendVerdict(d, 'changes')"
                    >
                        {{
                            verdictFor === d.id
                                ? 'Enviar cambios'
                                : 'Pedir cambios'
                        }}
                    </button>
                </div>
                <p
                    v-if="verdictForm.errors.note"
                    class="text-[12px] text-destructive"
                >
                    {{ verdictForm.errors.note }}
                </p>
            </div>
        </article>
    </section>

    <h2
        class="mt-10 text-[12px] font-medium tracking-wide text-muted-foreground uppercase"
    >
        Comentarios
    </h2>

    <ul class="mt-3 space-y-3">
        <li
            v-for="c in comments"
            :key="c.id"
            class="rounded-lg border p-3"
            :class="
                c.from_client
                    ? 'border-border bg-card'
                    : 'border-primary/25 bg-primary/5'
            "
        >
            <div class="flex items-center gap-2 text-[12.5px]">
                <span class="font-medium">{{
                    c.is_mine ? 'Tú' : c.author
                }}</span>
                <span v-if="!c.from_client" class="text-primary">· equipo</span>
                <span
                    v-if="c.created_at"
                    class="ml-auto text-muted-foreground"
                    >{{ relativeTime(c.created_at) }}</span
                >
            </div>
            <div class="mt-1.5 text-[14px]">
                <MarkdownContent :source="c.body" />
            </div>
        </li>
        <li
            v-if="comments.length === 0"
            class="text-[13.5px] text-muted-foreground"
        >
            Aún no hay comentarios. Si tienes dudas sobre esta tarea, escríbelas
            aquí.
        </li>
    </ul>

    <form class="mt-4" @submit.prevent="submit">
        <label for="portal-comment" class="sr-only">Tu comentario</label>
        <textarea
            id="portal-comment"
            v-model="form.body"
            rows="3"
            placeholder="Escribe un comentario…"
            class="w-full rounded-lg border border-input bg-card px-3 py-2 text-[14px] outline-none focus:ring-2 focus:ring-ring/40"
        />
        <p v-if="form.errors.body" class="mt-1 text-[12.5px] text-destructive">
            {{ form.errors.body }}
        </p>
        <div class="mt-2 flex justify-end">
            <button
                type="submit"
                :disabled="form.processing || form.body.trim() === ''"
                class="rounded-md bg-primary px-3 py-1.5 text-[13px] font-medium text-primary-foreground transition-colors hover:bg-primary/90 disabled:opacity-50"
            >
                Enviar comentario
            </button>
        </div>
    </form>
</template>
