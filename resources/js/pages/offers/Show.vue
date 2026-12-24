<script setup lang="ts">
import { Head, Link, router, useForm } from '@inertiajs/vue3';
import { ArrowLeft, Bot, Clock, Link2, Send, Trash2, X } from 'lucide-vue-next';
import { computed, reactive, watch } from 'vue';
import { toast } from 'vue-sonner';
import DeckFrame from '@/components/clients/DeckFrame.vue';
import InputError from '@/components/InputError.vue';
import MarkdownContent from '@/components/repo/MarkdownContent.vue';
import StatusIcon from '@/components/repo/StatusIcon.vue';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import {
    centsToInput,
    formatEuros,
    PACKAGE_STATUS,
    toNumber,
} from '@/lib/money';
import { relativeTime } from '@/lib/utils';

type IssueRef = {
    id: number;
    identifier: string;
    title: string;
    state: { type: string; color: string; name?: string } | null;
};
type PkgTask = IssueRef & { attached: boolean };
type PkgStory = PkgTask & {
    summary: string | null;
    area: string | null;
    whole: boolean;
    of: number;
    can_include: boolean;
    progress: { total: number; completed: number; percent: number };
    tasks: PkgTask[];
};
type Pkg = {
    id: number;
    title: string;
    description: string | null;
    price_cents: number;
    lead_time_days: number | null;
    status: 'pending' | 'accepted' | 'rejected';
    depends_on: number[];
    issues: IssueRef[];
    stories: PkgStory[];
    tasks: PkgTask[];
};

const props = defineProps<{
    offer: {
        id: number;
        number: string;
        title: string;
        intro: string | null;
        status: 'draft' | 'sent';
        vat_rate: number;
        valid_until: string | null;
        client: { id: number; name: string };
        packages: Pkg[];
        totals: {
            subtotal_cents: number;
            vat_cents: number;
            total_cents: number;
        };
    };
    deck: {
        id: number;
        version: number;
        title: string;
        slides: number;
        by: string | null;
        by_agent: boolean;
        created_at: string | null;
        url: string;
        shared_version: number | null;
        shared_url: string | null;
    } | null;
    candidates: Array<
        IssueRef & {
            project: string | null;
            taken: boolean;
            kind: 'story' | 'task';
            tasks: number;
        }
    >;
    client_packages: Array<{
        id: number;
        title: string;
        offer: string;
        status: string;
    }>;
    cycles: Array<{ id: number; name: string; number: number }>;
    can_manage: boolean;
}>();

const base = `/offers/${props.offer.id}`;
const draft = computed(
    () => props.offer.status === 'draft' && props.can_manage,
);
const opts = { preserveScroll: true };

const settings = useForm({
    title: props.offer.title,
    intro: props.offer.intro ?? '',
    vat_rate: props.offer.vat_rate,
    valid_until: props.offer.valid_until ?? '',
});

const newPkg = useForm({
    title: '',
    price: '',
    lead_time_days: '',
    description: '',
});

// Per-package edit buffers.
const edits = reactive<
    Record<
        number,
        {
            title: string;
            price: string;
            lead_time_days: string;
            description: string;
        }
    >
>({});
watch(
    () => props.offer.packages,
    (packages) => {
        // Fill buffers for packages added since the last visit; keep
        // in-progress edits of the others.
        for (const p of packages) {
            edits[p.id] ??= {
                title: p.title,
                price: centsToInput(p.price_cents),
                lead_time_days: p.lead_time_days?.toString() ?? '',
                description: p.description ?? '',
            };
        }
    },
    { immediate: true },
);

const free = computed(() => props.candidates.filter((c) => !c.taken));
const freeStories = computed(() =>
    free.value.filter((c) => c.kind === 'story'),
);
const freeTasks = computed(() => free.value.filter((c) => c.kind === 'task'));
const pkgTitle = (id: number) =>
    props.client_packages.find((p) => p.id === id)?.title ?? `#${id}`;

function saveSettings(): void {
    settings
        .transform((data) => ({ ...data, vat_rate: toNumber(data.vat_rate) }))
        .patch(base, opts);
}

function addPackage(): void {
    newPkg
        .transform((data) => ({
            ...data,
            lead_time_days: toNumber(data.lead_time_days),
        }))
        .post(`${base}/packages`, {
            ...opts,
            onSuccess: () => newPkg.reset(),
        });
}

function savePackage(p: Pkg): void {
    const edit = edits[p.id]!;
    router.patch(
        `${base}/packages/${p.id}`,
        { ...edit, lead_time_days: toNumber(edit.lead_time_days) },
        opts,
    );
}

function removePackage(p: Pkg): void {
    if (confirm(`¿Eliminar el paquete «${p.title}»?`)) {
        router.delete(`${base}/packages/${p.id}`, opts);
    }
}

function setIssues(p: Pkg, ids: number[]): void {
    router.put(`${base}/packages/${p.id}/issues`, { issue_ids: ids }, opts);
}

function without(p: Pkg, ids: number[]): void {
    setIssues(
        p,
        p.issues.map((x) => x.id).filter((id) => !ids.includes(id)),
    );
}

// The whole historia instead of the tasks picked from it.
function includeWhole(p: Pkg, s: PkgStory): void {
    setIssues(p, [...p.issues.map((x) => x.id), s.id]);
}

// What to take out so the historia leaves the package.
function storyIds(s: PkgStory): number[] {
    return [s, ...s.tasks].filter((x) => x.attached).map((x) => x.id);
}

function setDeps(p: Pkg, ids: number[]): void {
    router.put(
        `${base}/packages/${p.id}/dependencies`,
        { package_ids: ids },
        opts,
    );
}

function addFromSprint(p: Pkg, cycleId: number): void {
    router.post(`${base}/packages/${p.id}/sprint`, { cycle_id: cycleId }, opts);
}

function shareDeck(): void {
    router.post(
        `${base}/presentation/${props.deck!.id}/share`,
        {},
        {
            ...opts,
            onError: (e) => toast.error(Object.values(e)[0] as string),
        },
    );
}

function hideDeck(): void {
    router.delete(`${base}/presentation/share`, opts);
}

// What the client gets to see, in one sentence.
const deckState = computed(() => {
    const d = props.deck;

    if (!d || d.shared_version === null) {
        return 'El cliente no la ve todavía.';
    }

    const which =
        d.shared_version === d.version
            ? 'esta versión'
            : `la versión ${d.shared_version}, no esta`;

    return props.offer.status === 'draft'
        ? `Al enviar la oferta, el cliente verá ${which}.`
        : `El cliente ve ${which}.`;
});

function send(): void {
    const unseen =
        props.deck && props.deck.shared_version === null
            ? '\n\nOjo: la presentación no se enseñará al cliente. Puedes enseñarla ahora o después.'
            : '';

    if (
        confirm(
            `¿Enviar la oferta ${props.offer.number} a ${props.offer.client.name}? Después no se podrá modificar.${unseen}`,
        )
    ) {
        router.post(`${base}/send`, {}, opts);
    }
}

function pick(e: Event): number {
    const el = e.target as HTMLSelectElement;
    const v = Number(el.value);
    el.value = '';

    return v;
}
</script>

<template>
    <Head :title="`${offer.number} · ${offer.title}`" />

    <div class="flex h-full flex-1 flex-col overflow-hidden">
        <header
            class="flex shrink-0 flex-wrap items-center gap-3 border-b border-border px-5 py-3"
        >
            <Link
                href="/offers"
                class="text-muted-foreground hover:text-foreground"
                aria-label="Volver a ofertas"
            >
                <ArrowLeft class="size-4" />
            </Link>
            <span class="font-mono text-[12px] text-muted-foreground">{{
                offer.number
            }}</span>
            <h1 class="text-[13px] font-medium">{{ offer.title }}</h1>
            <Link
                :href="`/clients/${offer.client.id}`"
                class="text-[13px] text-muted-foreground hover:underline"
                >{{ offer.client.name }}</Link
            >
            <span
                class="rounded px-1.5 py-0.5 text-[11px]"
                :class="
                    offer.status === 'draft'
                        ? 'bg-muted text-muted-foreground'
                        : 'bg-primary/10 text-primary'
                "
                >{{ offer.status === 'draft' ? 'Borrador' : 'Enviada' }}</span
            >
            <Button v-if="draft" size="sm" class="ml-auto h-7" @click="send">
                <Send class="size-3.5" /> Enviar al cliente
            </Button>
        </header>

        <div class="flex-1 overflow-y-auto px-5 py-6">
            <div class="mx-auto max-w-4xl">
                <InputError
                    :message="
                        ($page.props.errors as Record<string, string>).offer
                    "
                    class="mb-4"
                />

                <!-- Offer settings -->
                <form
                    v-if="draft"
                    class="grid gap-4 rounded-lg border border-border bg-card p-4"
                    @submit.prevent="saveSettings"
                >
                    <div class="grid gap-4 sm:grid-cols-[1fr_110px_160px]">
                        <div class="grid gap-1.5">
                            <Label for="o-title">Título</Label>
                            <Input id="o-title" v-model="settings.title" />
                        </div>
                        <div class="grid gap-1.5">
                            <Label for="o-vat">IVA (%)</Label>
                            <Input
                                id="o-vat"
                                v-model="settings.vat_rate"
                                type="number"
                                min="0"
                                max="100"
                            />
                        </div>
                        <div class="grid gap-1.5">
                            <Label for="o-valid">Válida hasta</Label>
                            <Input
                                id="o-valid"
                                v-model="settings.valid_until"
                                type="date"
                            />
                        </div>
                    </div>
                    <div class="grid gap-1.5">
                        <Label for="o-intro"
                            >Introducción para el cliente (markdown)</Label
                        >
                        <textarea
                            id="o-intro"
                            v-model="settings.intro"
                            rows="3"
                            class="rounded-md border border-input bg-transparent px-3 py-2 text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring/40"
                        />
                    </div>
                    <div class="flex justify-end">
                        <Button
                            type="submit"
                            size="sm"
                            variant="secondary"
                            :disabled="!settings.isDirty || settings.processing"
                            >Guardar</Button
                        >
                    </div>
                </form>
                <div v-else-if="offer.intro" class="text-[14px]">
                    <MarkdownContent :source="offer.intro" />
                </div>

                <!-- Presentation: agents write it, a person shows it -->
                <section class="mt-8" data-test="deck">
                    <h2 class="text-[13px] font-medium">Presentación</h2>
                    <p
                        v-if="!deck"
                        class="mt-1 text-[13px] text-muted-foreground"
                    >
                        Pídesela a un agente: «haz la presentación de la oferta
                        {{ offer.number }}». La verás aquí antes que el cliente.
                    </p>
                    <template v-else>
                        <div
                            class="mt-1 mb-3 flex flex-wrap items-center gap-x-4 gap-y-2"
                        >
                            <p
                                class="w-full min-w-0 text-[13px] md:w-auto md:flex-1"
                            >
                                {{ deckState }}
                                <span class="block text-muted-foreground">
                                    Versión {{ deck.version }},
                                    {{ deck.slides }}
                                    {{
                                        deck.slides === 1
                                            ? 'diapositiva'
                                            : 'diapositivas'
                                    }},
                                    <Bot
                                        v-if="deck.by_agent"
                                        class="inline size-3.5"
                                    />
                                    {{ deck.by ?? 'alguien' }}
                                    {{
                                        deck.created_at
                                            ? relativeTime(deck.created_at)
                                            : ''
                                    }}.
                                    <a
                                        v-if="
                                            deck.shared_url &&
                                            deck.shared_version !== deck.version
                                        "
                                        :href="deck.shared_url"
                                        target="_blank"
                                        rel="noopener"
                                        class="underline"
                                        >Abrir la versión
                                        {{ deck.shared_version }}</a
                                    >
                                </span>
                            </p>
                            <a
                                :href="deck.url"
                                target="_blank"
                                rel="noopener"
                                class="hidden text-[13px] text-muted-foreground hover:text-foreground hover:underline md:inline"
                                >Abrir en otra pestaña</a
                            >
                            <template v-if="can_manage">
                                <Button
                                    v-if="deck.shared_version !== null"
                                    size="sm"
                                    variant="ghost"
                                    @click="hideDeck"
                                    >Dejar de enseñarla</Button
                                >
                                <Button
                                    v-if="deck.shared_version !== deck.version"
                                    size="sm"
                                    @click="shareDeck"
                                    >Enseñar al cliente</Button
                                >
                            </template>
                        </div>
                        <DeckFrame :url="deck.url" :title="deck.title" />
                    </template>
                </section>

                <!-- Packages -->
                <h2
                    class="mt-8 mb-2 text-[12px] font-medium tracking-wide text-muted-foreground uppercase"
                >
                    Paquetes
                </h2>

                <section
                    v-for="p in offer.packages"
                    :key="p.id"
                    class="mb-3 rounded-lg border border-border bg-card"
                >
                    <header class="flex flex-wrap items-start gap-3 p-4">
                        <template v-if="draft">
                            <div
                                class="grid flex-1 gap-2 sm:grid-cols-[1fr_140px_110px]"
                            >
                                <Input
                                    v-model="edits[p.id].title"
                                    :aria-label="`Título de ${p.title}`"
                                />
                                <Input
                                    v-model="edits[p.id].price"
                                    :aria-label="`Precio de ${p.title} (€ sin IVA)`"
                                    placeholder="0,00 €"
                                    class="tabular-nums"
                                />
                                <Input
                                    v-model="edits[p.id].lead_time_days"
                                    type="number"
                                    min="0"
                                    :aria-label="`Plazo de ${p.title} (días)`"
                                    placeholder="días"
                                />
                                <textarea
                                    v-model="edits[p.id].description"
                                    rows="2"
                                    placeholder="Descripción para el cliente (opcional)"
                                    class="rounded-md border border-input bg-transparent px-3 py-2 text-sm outline-none sm:col-span-3"
                                />
                            </div>
                            <div class="flex flex-col gap-1">
                                <Button
                                    size="sm"
                                    variant="secondary"
                                    class="h-7"
                                    @click="savePackage(p)"
                                    >Guardar</Button
                                >
                                <Button
                                    size="sm"
                                    variant="ghost"
                                    class="h-7 text-muted-foreground"
                                    @click="removePackage(p)"
                                >
                                    <Trash2 class="size-3.5" />
                                </Button>
                            </div>
                        </template>
                        <template v-else>
                            <div class="min-w-0 flex-1">
                                <div class="flex items-center gap-2">
                                    <h3 class="text-[14.5px] font-medium">
                                        {{ p.title }}
                                    </h3>
                                    <span
                                        class="rounded px-1.5 py-0.5 text-[11px]"
                                        :class="PACKAGE_STATUS[p.status].class"
                                        >{{
                                            PACKAGE_STATUS[p.status].label
                                        }}</span
                                    >
                                </div>
                                <p
                                    v-if="p.description"
                                    class="mt-1 text-[13px] text-muted-foreground"
                                >
                                    {{ p.description }}
                                </p>
                            </div>
                            <div class="text-right">
                                <div
                                    class="text-[15px] font-semibold tabular-nums"
                                >
                                    {{ formatEuros(p.price_cents) }}
                                </div>
                                <div
                                    v-if="p.lead_time_days"
                                    class="inline-flex items-center gap-1 text-[12px] text-muted-foreground"
                                >
                                    <Clock class="size-3" />
                                    {{ p.lead_time_days }} días
                                </div>
                            </div>
                        </template>
                    </header>

                    <!-- Dependencies -->
                    <div
                        class="flex flex-wrap items-center gap-1.5 border-t border-border px-4 py-2 text-[12.5px]"
                    >
                        <Link2 class="size-3.5 text-muted-foreground" />
                        <span class="text-muted-foreground">Requiere:</span>
                        <span
                            v-if="!p.depends_on.length"
                            class="text-muted-foreground"
                            >nada</span
                        >
                        <span
                            v-for="d in p.depends_on"
                            :key="d"
                            class="inline-flex items-center gap-1 rounded bg-muted px-1.5 py-0.5"
                        >
                            {{ pkgTitle(d) }}
                            <button
                                v-if="draft"
                                type="button"
                                class="text-muted-foreground hover:text-foreground"
                                :aria-label="`Quitar dependencia ${pkgTitle(d)}`"
                                @click="
                                    setDeps(
                                        p,
                                        p.depends_on.filter((x) => x !== d),
                                    )
                                "
                            >
                                <X class="size-3" />
                            </button>
                        </span>
                        <select
                            v-if="draft"
                            class="ml-1 rounded border border-input px-1.5 py-0.5 text-[12px]"
                            @change="
                                (e) => setDeps(p, [...p.depends_on, pick(e)])
                            "
                        >
                            <option value="">+ dependencia…</option>
                            <option
                                v-for="cp in client_packages.filter(
                                    (x) =>
                                        x.id !== p.id &&
                                        !p.depends_on.includes(x.id),
                                )"
                                :key="cp.id"
                                :value="cp.id"
                            >
                                {{ cp.title }} ({{ cp.offer }})
                            </option>
                        </select>
                    </div>

                    <!-- What it includes, as the client will read it -->
                    <div
                        v-for="s in p.stories"
                        :key="s.id"
                        class="border-t border-border px-4 py-2.5 text-[13px]"
                        data-test="package-story"
                    >
                        <div class="flex items-start gap-2">
                            <div class="min-w-0 flex-1">
                                <Link
                                    :href="`/issues/${s.identifier}`"
                                    class="text-[13.5px] font-medium hover:underline"
                                    >{{ s.title }}</Link
                                >
                                <p
                                    v-if="s.summary"
                                    class="mt-0.5 line-clamp-2 text-muted-foreground"
                                >
                                    {{ s.summary }}
                                </p>
                                <p v-else class="mt-0.5 text-warning">
                                    Sin resumen para el cliente: solo verá el
                                    título.
                                </p>
                            </div>
                            <button
                                v-if="draft && s.can_include"
                                type="button"
                                class="shrink-0 rounded px-1.5 py-0.5 text-[12px] text-primary hover:bg-accent"
                                @click="includeWhole(p, s)"
                            >
                                Incluir entera
                            </button>
                            <button
                                v-if="draft && storyIds(s).length"
                                type="button"
                                class="shrink-0 p-0.5 text-muted-foreground hover:text-foreground"
                                :aria-label="`Quitar «${s.title}»`"
                                @click="without(p, storyIds(s))"
                            >
                                <X class="size-3.5" />
                            </button>
                        </div>
                        <details v-if="s.tasks.length" class="mt-1">
                            <summary
                                class="cursor-pointer text-[12.5px] text-muted-foreground hover:text-foreground"
                            >
                                {{
                                    s.whole || s.tasks.length >= s.of
                                        ? `${s.tasks.length} ${s.tasks.length === 1 ? 'tarea' : 'tareas'}`
                                        : `Incluye ${s.tasks.length} de sus ${s.of} tareas`
                                }}, {{ s.progress.percent }} % hecho
                            </summary>
                            <ul class="mt-1">
                                <li
                                    v-for="i in s.tasks"
                                    :key="i.id"
                                    class="flex items-center gap-2 py-0.5"
                                >
                                    <StatusIcon
                                        :type="i.state?.type"
                                        :color="i.state?.color"
                                        :title="i.state?.name"
                                    />
                                    <Link
                                        :href="`/issues/${i.identifier}`"
                                        class="shrink-0 font-mono text-[12px] text-muted-foreground hover:underline"
                                        >{{ i.identifier }}</Link
                                    >
                                    <span class="min-w-0 truncate">{{
                                        i.title
                                    }}</span>
                                    <button
                                        v-if="draft && i.attached"
                                        type="button"
                                        class="ml-auto shrink-0 text-muted-foreground hover:text-foreground"
                                        :aria-label="`Quitar ${i.identifier}`"
                                        @click="without(p, [i.id])"
                                    >
                                        <X class="size-3.5" />
                                    </button>
                                </li>
                            </ul>
                        </details>
                    </div>
                    <details
                        v-if="p.tasks.length"
                        class="border-t border-border px-4 py-2 text-[13px]"
                        :open="!p.stories.length"
                    >
                        <summary
                            class="cursor-pointer text-[12.5px] text-muted-foreground hover:text-foreground"
                        >
                            {{ p.stories.length ? 'Otras tareas' : 'Tareas' }}
                            ({{ p.tasks.length }})
                        </summary>
                        <ul class="mt-1">
                            <li
                                v-for="i in p.tasks"
                                :key="i.id"
                                class="flex items-center gap-2 py-0.5"
                            >
                                <StatusIcon
                                    :type="i.state?.type"
                                    :color="i.state?.color"
                                    :title="i.state?.name"
                                />
                                <Link
                                    :href="`/issues/${i.identifier}`"
                                    class="shrink-0 font-mono text-[12px] text-muted-foreground hover:underline"
                                    >{{ i.identifier }}</Link
                                >
                                <span class="min-w-0 truncate">{{
                                    i.title
                                }}</span>
                                <button
                                    v-if="draft && i.attached"
                                    type="button"
                                    class="ml-auto shrink-0 text-muted-foreground hover:text-foreground"
                                    :aria-label="`Quitar ${i.identifier}`"
                                    @click="without(p, [i.id])"
                                >
                                    <X class="size-3.5" />
                                </button>
                            </li>
                        </ul>
                    </details>
                    <p
                        v-if="!p.stories.length && !p.tasks.length"
                        class="border-t border-border px-4 py-2.5 text-[13px] text-muted-foreground"
                    >
                        Sin historias ni tareas todavía.
                    </p>
                    <div
                        v-if="draft"
                        class="flex flex-wrap gap-2 border-t border-border px-4 py-2"
                    >
                        <select
                            class="min-w-0 flex-1 rounded border border-input px-1.5 py-1 text-[12.5px]"
                            :disabled="!free.length"
                            @change="
                                (e) =>
                                    setIssues(p, [
                                        ...p.issues.map((x) => x.id),
                                        pick(e),
                                    ])
                            "
                        >
                            <option value="">
                                {{
                                    free.length
                                        ? '+ Añadir historia o tarea…'
                                        : 'No queda trabajo libre de este cliente'
                                }}
                            </option>
                            <optgroup
                                v-if="freeStories.length"
                                label="Historias"
                            >
                                <option
                                    v-for="c in freeStories"
                                    :key="c.id"
                                    :value="c.id"
                                >
                                    {{ c.title }} ({{ c.tasks }}
                                    {{ c.tasks === 1 ? 'tarea' : 'tareas' }})
                                </option>
                            </optgroup>
                            <optgroup v-if="freeTasks.length" label="Tareas">
                                <option
                                    v-for="c in freeTasks"
                                    :key="c.id"
                                    :value="c.id"
                                >
                                    {{ c.identifier }} {{ c.title
                                    }}{{ c.project ? ` (${c.project})` : '' }}
                                </option>
                            </optgroup>
                        </select>
                        <select
                            v-if="cycles.length"
                            class="rounded border border-input px-1.5 py-1 text-[12.5px]"
                            @change="(e) => addFromSprint(p, pick(e))"
                        >
                            <option value="">+ Tareas de un sprint…</option>
                            <option
                                v-for="c in cycles"
                                :key="c.id"
                                :value="c.id"
                            >
                                {{ c.name || `Sprint ${c.number}` }}
                            </option>
                        </select>
                    </div>
                </section>

                <!-- New package -->
                <form
                    v-if="draft"
                    class="grid gap-2 rounded-lg border border-dashed border-border p-4 sm:grid-cols-[1fr_140px_110px_auto]"
                    @submit.prevent="addPackage"
                >
                    <Input
                        v-model="newPkg.title"
                        placeholder="Nuevo paquete: p. ej. «Citas online»"
                        aria-label="Título del nuevo paquete"
                    />
                    <Input
                        v-model="newPkg.price"
                        placeholder="Precio €"
                        aria-label="Precio del nuevo paquete (sin IVA)"
                        class="tabular-nums"
                    />
                    <Input
                        v-model="newPkg.lead_time_days"
                        type="number"
                        min="0"
                        placeholder="Días"
                        aria-label="Plazo del nuevo paquete (días)"
                    />
                    <Button
                        type="submit"
                        size="sm"
                        class="h-9"
                        :disabled="newPkg.processing || !newPkg.title"
                        >Añadir</Button
                    >
                    <InputError
                        :message="newPkg.errors.title || newPkg.errors.price"
                        class="sm:col-span-4"
                    />
                </form>

                <!-- Totals -->
                <dl
                    class="mt-6 ml-auto grid w-full max-w-xs grid-cols-2 gap-y-1 text-[13.5px] tabular-nums"
                >
                    <dt class="text-muted-foreground">Base imponible</dt>
                    <dd class="text-right">
                        {{ formatEuros(offer.totals.subtotal_cents) }}
                    </dd>
                    <dt class="text-muted-foreground">
                        IVA ({{ offer.vat_rate }} %)
                    </dt>
                    <dd class="text-right">
                        {{ formatEuros(offer.totals.vat_cents) }}
                    </dd>
                    <dt class="font-medium">Total</dt>
                    <dd class="text-right font-semibold">
                        {{ formatEuros(offer.totals.total_cents) }}
                    </dd>
                </dl>
            </div>
        </div>
    </div>
</template>
