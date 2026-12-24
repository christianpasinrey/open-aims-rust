<script setup lang="ts">
import { Head, Link, useForm } from '@inertiajs/vue3';
import {
    Bot,
    GitCompareArrows,
    MessageCircleQuestion,
    Scale,
    Trophy,
} from 'lucide-vue-next';
import { computed, ref } from 'vue';
import DeliveryCard from '@/components/review/DeliveryCard.vue';
import IdeasPanel from '@/components/review/IdeasPanel.vue';
import type { Idea } from '@/components/review/IdeasPanel.vue';
import QuestionsPanel from '@/components/review/QuestionsPanel.vue';
import type { Question as QuestionItem } from '@/components/review/QuestionsPanel.vue';
import type { Delivery, WorkLink } from '@/components/review/types';
import WorkLinks from '@/components/review/WorkLinks.vue';
import { Button } from '@/components/ui/button';

type Question = {
    identifier: string;
    title: string;
    asked_by: string | null;
    question: string | null;
    items: QuestionItem[];
    since: string | null;
};

type Review = Delivery & {
    links: WorkLink[];
    issue: { identifier: string; title: string; appetite: string | null };
    changes: {
        files: number;
        modules: string[];
        untested: boolean;
        tests: number;
        collisions: number;
    } | null;
};

type Variant = {
    label: string;
    identifier: string;
    state: { name: string; type: string; color: string } | null;
    assignee: { name: string; is_agent: boolean } | null;
    delivery: Delivery | null;
};

type Comparison = {
    identifier: string;
    title: string;
    criteria: { id: number; text: string }[];
    decision: {
        chosen: string | null;
        rationale: string;
        by: string | null;
        at: string | null;
    } | null;
    variants: Variant[];
};

type Metrics = {
    days: number;
    approved: number;
    first_pass_rate: number | null;
    avg_rounds: number | null;
    median_hours_to_decision: number | null;
    reopened_after_done: number;
    pending_review: number;
};

const props = defineProps<{
    questions: Question[];
    ideas: Idea[];
    reviews: Review[];
    comparisons: Comparison[];
    metrics: Metrics;
    can_decide: boolean;
}>();

const appetiteLabel: Record<string, string> = {
    tarde: 'una tarde',
    dia: 'un día',
    semana: 'una semana',
};

// One decision form per intent being compared.
const deciding = ref<string | null>(null);
const decideForm = useForm({ winner: '', rationale: '' });

function startDecide(c: Comparison, label: string) {
    deciding.value = c.identifier;
    decideForm.winner = label;
    decideForm.rationale = '';
}

function submitDecision(c: Comparison) {
    decideForm.post(`/issues/${c.identifier}/decision`, {
        preserveScroll: true,
        onSuccess: () => (deciding.value = null),
    });
}

function hours(h: number | null): string {
    if (h === null) {
        return '—';
    }

    return h < 48 ? `${h} h` : `${Math.round(h / 24)} d`;
}

// Computed: the page stays while what waits is decided one by one.
const total = computed(
    () =>
        props.questions.reduce((n, q) => n + Math.max(1, q.items.length), 0) +
        props.reviews.length +
        props.comparisons.length +
        props.ideas.length,
);
</script>

<template>
    <Head title="Para decidir" />

    <div class="flex h-full flex-1 flex-col overflow-hidden">
        <header
            class="flex shrink-0 items-center gap-3 border-b border-border px-5 py-3"
        >
            <Scale class="size-4 text-muted-foreground" />
            <h1 class="text-[13px] font-medium">Para decidir</h1>
            <span v-if="total" class="text-[12px] text-muted-foreground">{{
                total
            }}</span>
        </header>

        <div class="flex-1 overflow-y-auto">
            <div class="mx-auto w-full max-w-6xl space-y-8 px-4 py-5 md:px-6">
                <section
                    v-if="!total"
                    class="rounded-xl border border-dashed border-border p-8 text-center"
                >
                    <p class="text-[15px] font-medium">Nada pendiente</p>
                    <p class="mt-1 text-[13px] text-muted-foreground">
                        Aquí llegan las preguntas de los agentes, las entregas
                        para aprobar o devolver, las variantes para comparar y
                        las ideas nuevas que proponen.
                    </p>
                </section>

                <!-- Questions -->
                <section v-if="questions.length" class="space-y-2">
                    <h2
                        class="flex items-center gap-2 text-[13px] font-medium text-brand"
                    >
                        <MessageCircleQuestion class="size-4" /> Preguntas
                        esperando respuesta
                    </h2>
                    <article
                        v-for="q in questions"
                        :key="q.identifier"
                        class="rounded-xl border border-brand/40 p-3"
                        :data-test="`questions-${q.identifier}`"
                    >
                        <Link
                            :href="`/issues/${q.identifier}`"
                            class="block min-w-0 hover:underline"
                        >
                            <span
                                class="block truncate text-[14px] font-medium"
                                >{{ q.title }}</span
                            >
                            <span
                                class="flex flex-wrap items-center gap-x-1.5 text-[12.5px] text-muted-foreground"
                            >
                                <Bot class="size-3.5" />
                                {{ q.identifier }}, pregunta de
                                {{ q.asked_by ?? 'alguien' }}
                                <template v-if="q.items.length > 1"
                                    >({{ q.items.length }})</template
                                >
                            </span>
                        </Link>
                        <QuestionsPanel
                            v-if="q.items.length"
                            class="mt-2"
                            bare
                            :questions="q.items"
                            :can-answer="can_decide"
                        />
                        <Link
                            v-else
                            :href="`/issues/${q.identifier}`"
                            class="mt-1 line-clamp-3 block text-[14px] whitespace-pre-line hover:underline"
                        >
                            {{
                                q.question ??
                                'La pregunta está en los comentarios de la tarea.'
                            }}
                        </Link>
                    </article>
                </section>

                <!-- Variants side by side -->
                <section
                    v-for="c in comparisons"
                    :key="c.identifier"
                    class="space-y-3"
                    :data-test="`compare-${c.identifier}`"
                >
                    <h2 class="flex items-center gap-2 text-[13px] font-medium">
                        <GitCompareArrows class="size-4" /> Comparar versiones ·
                        <Link
                            :href="`/issues/${c.identifier}`"
                            class="hover:underline"
                            ><span class="font-mono">{{ c.identifier }}</span>
                            {{ c.title }}</Link
                        >
                    </h2>
                    <ul
                        v-if="c.criteria.length"
                        class="flex flex-wrap gap-1.5 text-[12px] text-muted-foreground"
                    >
                        <li
                            v-for="cr in c.criteria"
                            :key="cr.id"
                            class="rounded-full border border-border px-2 py-0.5"
                        >
                            {{ cr.text }}
                        </li>
                    </ul>
                    <div
                        class="-mx-4 flex snap-x scroll-px-4 gap-3 overflow-x-auto px-4 pb-2 md:mx-0 md:grid md:grid-cols-[repeat(auto-fit,minmax(300px,1fr))] md:overflow-visible md:px-0"
                    >
                        <article
                            v-for="v in c.variants"
                            :key="v.label"
                            class="flex w-[320px] shrink-0 snap-start flex-col rounded-xl border bg-card p-4 md:w-auto"
                            :class="
                                c.decision?.chosen === v.label
                                    ? 'border-success'
                                    : 'border-border'
                            "
                        >
                            <header class="mb-3 flex items-center gap-2">
                                <span
                                    class="flex size-8 items-center justify-center rounded-full bg-muted text-[14px] font-semibold"
                                    >{{ v.label }}</span
                                >
                                <div class="min-w-0 flex-1">
                                    <div class="text-[13px] font-medium">
                                        Variante {{ v.label }}
                                    </div>
                                    <div
                                        class="text-[12px] text-muted-foreground"
                                    >
                                        {{ v.assignee?.name ?? 'Sin asignar' }}
                                        · {{ v.state?.name }}
                                    </div>
                                </div>
                                <Trophy
                                    v-if="c.decision?.chosen === v.label"
                                    class="size-4 text-success"
                                />
                            </header>
                            <DeliveryCard
                                v-if="v.delivery"
                                :delivery="v.delivery"
                                compact
                            />
                            <p
                                v-else
                                class="py-6 text-center text-[12.5px] text-muted-foreground"
                            >
                                Aún sin entregar
                            </p>
                            <div
                                v-if="can_decide && !c.decision && v.delivery"
                                class="mt-auto pt-3"
                            >
                                <Button
                                    variant="outline"
                                    class="h-10 w-full"
                                    @click="startDecide(c, v.label)"
                                >
                                    Elegir {{ v.label }}
                                </Button>
                            </div>
                        </article>
                    </div>
                    <form
                        v-if="deciding === c.identifier"
                        class="space-y-2 rounded-xl border border-border p-4"
                        @submit.prevent="submitDecision(c)"
                    >
                        <label class="block text-[13px] font-medium">
                            ¿Por qué la {{ decideForm.winner }}? Queda en el
                            registro con las capturas y vídeos de todas.
                            <textarea
                                v-model="decideForm.rationale"
                                rows="3"
                                required
                                class="mt-1 w-full rounded-md border border-input bg-background px-3 py-2 text-[14px]"
                                placeholder="Lo que viste que lo decidió."
                            />
                        </label>
                        <div class="flex gap-2">
                            <Button
                                type="submit"
                                class="h-10"
                                :disabled="decideForm.processing"
                                >Decidir</Button
                            >
                            <Button
                                type="button"
                                variant="ghost"
                                class="h-10"
                                @click="deciding = null"
                                >Cancelar</Button
                            >
                        </div>
                    </form>
                </section>

                <!-- Single deliveries -->
                <section v-if="reviews.length" class="space-y-3">
                    <h2 class="text-[13px] font-medium">
                        Entregas por revisar
                    </h2>
                    <div
                        class="grid gap-3 md:grid-cols-[repeat(auto-fill,minmax(360px,1fr))]"
                    >
                        <article
                            v-for="r in reviews"
                            :key="r.id"
                            class="rounded-xl border border-border bg-card p-4"
                            :data-test="`review-${r.id}`"
                        >
                            <Link
                                :href="`/issues/${r.issue.identifier}`"
                                class="mb-2 block text-[14px] font-medium hover:underline"
                            >
                                <span
                                    class="mr-1 font-mono text-[12px] text-muted-foreground"
                                    >{{ r.issue.identifier }}</span
                                >
                                {{ r.issue.title }}
                            </Link>
                            <p
                                v-if="r.issue.appetite"
                                class="mb-2 text-[12px] text-muted-foreground"
                            >
                                Apetito: {{ appetiteLabel[r.issue.appetite] }}
                            </p>
                            <Link
                                v-if="r.changes"
                                :href="`/issues/${r.issue.identifier}`"
                                class="mb-2 flex flex-wrap items-center gap-x-2 text-[12px] text-muted-foreground hover:underline"
                                data-test="review-changes"
                            >
                                <span
                                    >Tocó {{ r.changes.files }}
                                    {{
                                        r.changes.files === 1
                                            ? 'fichero'
                                            : 'ficheros'
                                    }}
                                    ·
                                    <span class="font-mono">{{
                                        r.changes.modules.join(', ')
                                    }}</span></span
                                >
                                <span
                                    v-if="r.changes.untested"
                                    class="text-destructive"
                                    >sin tests</span
                                >
                                <span v-else-if="r.changes.tests"
                                    >{{ r.changes.tests }}
                                    {{
                                        r.changes.tests === 1 ? 'test' : 'tests'
                                    }}</span
                                >
                                <span
                                    v-if="r.changes.collisions"
                                    class="font-medium text-brand"
                                    >choca con
                                    {{ r.changes.collisions }} PR</span
                                >
                            </Link>
                            <WorkLinks
                                v-if="r.links.length"
                                :links="r.links"
                                class="mb-3"
                            />
                            <DeliveryCard
                                :delivery="r"
                                :can-decide="can_decide"
                            />
                        </article>
                    </div>
                </section>
                <IdeasPanel
                    v-if="ideas.length"
                    :ideas="ideas"
                    :can-decide="can_decide"
                />
                <!-- Quality, not velocity: context, after what needs deciding -->
                <section
                    class="grid grid-cols-2 gap-2 border-t border-border pt-6 sm:grid-cols-3 lg:grid-cols-5"
                    data-test="metrics"
                >
                    <div
                        v-for="m in [
                            {
                                label: 'Aprobadas a la primera',
                                value:
                                    metrics.first_pass_rate === null
                                        ? '—'
                                        : `${metrics.first_pass_rate}%`,
                            },
                            {
                                label: 'Vueltas por entrega',
                                value: metrics.avg_rounds ?? '—',
                            },
                            {
                                label: 'De intención a decisión',
                                value: hours(metrics.median_hours_to_decision),
                            },
                            {
                                label: 'Reabiertas tras hechas',
                                value: metrics.reopened_after_done,
                            },
                            {
                                label: `Aprobadas (${metrics.days} días)`,
                                value: metrics.approved,
                            },
                        ]"
                        :key="m.label"
                        class="rounded-xl border border-border p-3"
                    >
                        <div class="text-[22px] font-semibold tabular-nums">
                            {{ m.value }}
                        </div>
                        <div class="text-[12px] text-muted-foreground">
                            {{ m.label }}
                        </div>
                    </div>
                </section>
            </div>
        </div>
    </div>
</template>
