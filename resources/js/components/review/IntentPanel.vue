<script setup lang="ts">
import { Link, router, useForm } from '@inertiajs/vue3';
import { Bot, GitCompareArrows, Plus, Target, X } from 'lucide-vue-next';
import { computed, nextTick, ref, watch } from 'vue';
import { Button } from '@/components/ui/button';
import DeliveryCard from './DeliveryCard.vue';
import type { Question } from './QuestionsPanel.vue';
import type { Delivery } from './types';

export type IssueReview = {
    criteria: { id: number; text: string }[];
    questions: Question[];
    appetite: 'tarde' | 'dia' | 'semana' | null;
    in_review: boolean;
    variant_label: string | null;
    variant_of: { identifier: string; title: string } | null;
    deliveries: Delivery[];
    comparison: {
        decision: {
            chosen: string | null;
            rationale: string;
            by: string | null;
        } | null;
        variants: {
            label: string;
            identifier: string;
            delivery: Delivery | null;
            state: { name: string } | null;
        }[];
    } | null;
    members: { id: number; name: string; is_agent: boolean }[];
    can_decide: boolean;
};

const props = defineProps<{ identifier: string; review: IssueReview }>();

// ----- Criteria: edited as a list, saved on blur/enter -----
const lines = ref<string[]>([]);
const listEl = ref<HTMLElement | null>(null);

// Re-sync from the server unless someone is typing in the list: a save
// coming back must not eat the line being written.
watch(
    () => props.review.criteria,
    (c) => {
        if (listEl.value?.contains(document.activeElement)) {
            return;
        }

        lines.value = c.map((x) => x.text);
    },
    { immediate: true },
);

const dirty = computed(
    () =>
        JSON.stringify(lines.value.filter((l) => l.trim())) !==
        JSON.stringify(props.review.criteria.map((c) => c.text)),
);

function saveCriteria() {
    if (!dirty.value) {
        return;
    }

    router.post(
        `/issues/${props.identifier}/criteria`,
        { criteria: lines.value.filter((l) => l.trim()) },
        { preserveScroll: true, preserveState: true },
    );
}

function addLine() {
    lines.value.push('');
    nextTick(() => {
        const inputs = listEl.value?.querySelectorAll('input');
        inputs?.[inputs.length - 1]?.focus();
    });
}

function removeLine(i: number) {
    lines.value.splice(i, 1);
    saveCriteria();
}

// ----- Appetite instead of estimate -----
const appetites = [
    { key: 'tarde', label: 'Una tarde' },
    { key: 'dia', label: 'Un día' },
    { key: 'semana', label: 'Una semana' },
] as const;

function setAppetite(key: IssueReview['appetite']) {
    router.patch(
        `/issues/${props.identifier}`,
        { appetite: props.review.appetite === key ? null : key },
        { preserveScroll: true, preserveState: true },
    );
}

// ----- Variants -----
const variantsOpen = ref(false);
const variantsForm = useForm<{
    count: number;
    assignees: (number | null)[];
    brief: string;
}>({ count: 3, assignees: [null, null, null], brief: '' });

watch(
    () => variantsForm.count,
    (n) => {
        variantsForm.assignees = Array.from(
            { length: n },
            (_, i) => variantsForm.assignees[i] ?? null,
        );
    },
);

function createVariants() {
    variantsForm.post(`/issues/${props.identifier}/variants`, {
        preserveScroll: true,
        onSuccess: () => (variantsOpen.value = false),
    });
}

const letters = 'ABCDE';
const current = computed(() =>
    props.review.deliveries.find((d) => d.status === 'submitted'),
);
const history = computed(() =>
    props.review.deliveries.filter((d) => d.status !== 'submitted'),
);
</script>

<template>
    <section
        class="mt-8 rounded-xl border border-border p-4"
        data-test="intent-panel"
    >
        <div class="flex flex-wrap items-center gap-2">
            <Target class="size-4 text-muted-foreground" />
            <h3
                class="text-[12px] font-medium tracking-wide text-muted-foreground uppercase"
            >
                Intención y calidad
            </h3>
            <span
                v-if="review.in_review"
                class="rounded bg-warning/15 px-1.5 py-0.5 text-[11px] font-medium text-warning"
                >En revisión</span
            >
            <Link
                v-if="review.variant_of"
                :href="`/issues/${review.variant_of.identifier}`"
                class="ml-auto text-[12px] text-muted-foreground hover:underline"
            >
                Variante {{ review.variant_label }} de
                {{ review.variant_of.identifier }}
            </Link>
        </div>

        <!-- Criteria -->
        <div class="mt-3">
            <div class="mb-1.5 text-[13px] font-medium">
                ¿Cómo sabremos que está bien?
            </div>
            <ul ref="listEl" class="space-y-1.5">
                <li
                    v-for="(_, i) in lines"
                    :key="i"
                    class="flex items-center gap-2"
                >
                    <span
                        class="w-5 shrink-0 text-right text-[12px] text-muted-foreground tabular-nums"
                        >{{ i + 1 }}</span
                    >
                    <input
                        v-model="lines[i]"
                        class="h-10 min-w-0 flex-1 rounded-md border border-input bg-background px-3 text-[14px]"
                        placeholder="Criterio de aceptación"
                        @blur="saveCriteria"
                        @keydown.enter.prevent="
                            saveCriteria();
                            addLine();
                        "
                    />
                    <button
                        type="button"
                        class="rounded-md p-2 text-muted-foreground hover:bg-accent"
                        aria-label="Quitar criterio"
                        @click="removeLine(i)"
                    >
                        <X class="size-4" />
                    </button>
                </li>
            </ul>
            <button
                type="button"
                class="mt-1.5 inline-flex min-h-9 items-center gap-1 rounded-md px-2 text-[13px] text-muted-foreground hover:bg-accent hover:text-foreground"
                @click="addLine"
            >
                <Plus class="size-3.5" /> Añadir criterio
            </button>
        </div>

        <!-- Appetite -->
        <div class="mt-4 flex flex-wrap items-center gap-2">
            <span class="text-[13px] font-medium">Cuánto vale la pena</span>
            <button
                v-for="a in appetites"
                :key="a.key"
                type="button"
                class="min-h-9 rounded-full border px-3 text-[13px]"
                :class="
                    review.appetite === a.key
                        ? 'border-brand bg-brand/10 font-medium'
                        : 'border-border text-muted-foreground hover:text-foreground'
                "
                @click="setAppetite(a.key)"
            >
                {{ a.label }}
            </button>
        </div>

        <!-- Variants -->
        <div v-if="!review.variant_label" class="mt-4">
            <div
                v-if="review.comparison"
                class="rounded-lg border border-border p-3"
            >
                <div class="flex flex-wrap items-center gap-2 text-[13px]">
                    <GitCompareArrows class="size-4" />
                    <span class="font-medium"
                        >{{ review.comparison.variants.length }} versiones</span
                    >
                    <Link
                        v-for="v in review.comparison.variants"
                        :key="v.label"
                        :href="`/issues/${v.identifier}`"
                        class="rounded-full border px-2 py-0.5 text-[12px] hover:bg-accent"
                        :class="
                            review.comparison.decision?.chosen === v.label
                                ? 'border-success text-success'
                                : 'border-border'
                        "
                    >
                        {{ v.label }} ·
                        {{
                            review.comparison.decision
                                ? review.comparison.decision.chosen === v.label
                                    ? 'elegida'
                                    : 'descartada'
                                : v.delivery
                                  ? 'entregada'
                                  : v.state?.name
                        }}
                    </Link>
                    <Link
                        v-if="!review.comparison.decision"
                        href="/decide"
                        class="ml-auto text-[12.5px] font-medium text-brand hover:underline"
                        >Comparar en Para decidir</Link
                    >
                </div>
                <p v-if="review.comparison.decision" class="mt-2 text-[13px]">
                    <span class="font-medium"
                        >Ganó la {{ review.comparison.decision.chosen }}</span
                    >
                    ({{ review.comparison.decision.by }}):
                    {{ review.comparison.decision.rationale }}
                </p>
            </div>
            <template v-else-if="review.can_decide">
                <Button
                    v-if="!variantsOpen"
                    variant="outline"
                    class="h-10"
                    @click="variantsOpen = true"
                >
                    <GitCompareArrows class="size-4" /> Probar varias versiones
                </Button>
                <form
                    v-else
                    class="space-y-3 rounded-lg border border-border p-3"
                    @submit.prevent="createVariants"
                >
                    <p class="text-[13px] text-muted-foreground">
                        Se crean como subtareas con estos criterios. Cada
                        responsable hace la suya y luego las comparas
                        funcionando.
                    </p>
                    <div class="flex items-center gap-2 text-[13px]">
                        Cuántas
                        <button
                            v-for="n in [2, 3, 4, 5]"
                            :key="n"
                            type="button"
                            class="size-9 rounded-md border"
                            :class="
                                variantsForm.count === n
                                    ? 'border-brand bg-brand/10 font-medium'
                                    : 'border-border'
                            "
                            @click="variantsForm.count = n"
                        >
                            {{ n }}
                        </button>
                    </div>
                    <div class="grid gap-2 sm:grid-cols-2">
                        <label
                            v-for="(_, i) in variantsForm.assignees"
                            :key="i"
                            class="flex items-center gap-2 text-[13px]"
                        >
                            <span class="w-5 font-semibold">{{
                                letters[i]
                            }}</span>
                            <select
                                v-model="variantsForm.assignees[i]"
                                class="h-10 min-w-0 flex-1 rounded-md border border-input bg-background px-2 text-[14px]"
                            >
                                <option :value="null">Sin asignar</option>
                                <option
                                    v-for="m in review.members"
                                    :key="m.id"
                                    :value="m.id"
                                >
                                    {{ m.is_agent ? '🤖 ' : '' }}{{ m.name }}
                                </option>
                            </select>
                        </label>
                    </div>
                    <textarea
                        v-model="variantsForm.brief"
                        rows="2"
                        class="w-full rounded-md border border-input bg-background px-3 py-2 text-[14px]"
                        placeholder="Qué explorar (opcional): p. ej. una con calendario, otra con lista…"
                    />
                    <div class="flex gap-2">
                        <Button
                            type="submit"
                            class="h-10"
                            :disabled="variantsForm.processing"
                            >Crear {{ variantsForm.count }} versiones</Button
                        >
                        <Button
                            type="button"
                            variant="ghost"
                            class="h-10"
                            @click="variantsOpen = false"
                            >Cancelar</Button
                        >
                    </div>
                </form>
            </template>
        </div>

        <!-- Deliveries -->
        <div
            v-if="current"
            class="mt-5 rounded-lg border border-warning/40 p-3"
        >
            <div class="mb-2 flex items-center gap-1.5 text-[13px] font-medium">
                <Bot class="size-4" /> Entrega por revisar
            </div>
            <DeliveryCard :delivery="current" :can-decide="review.can_decide" />
        </div>
        <details v-if="history.length" class="mt-4">
            <summary
                class="cursor-pointer text-[13px] text-muted-foreground select-none"
            >
                Entregas anteriores ({{ history.length }})
            </summary>
            <div class="mt-3 space-y-4">
                <div
                    v-for="d in history"
                    :key="d.id"
                    class="rounded-lg border border-border p-3"
                >
                    <DeliveryCard :delivery="d" />
                </div>
            </div>
        </details>
    </section>
</template>
