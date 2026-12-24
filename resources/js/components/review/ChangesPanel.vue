<script setup lang="ts">
import { Link } from '@inertiajs/vue3';
import {
    FlaskConical,
    FlaskConicalOff,
    GitPullRequest,
    TriangleAlert,
    Waypoints,
} from 'lucide-vue-next';
import { safeHref } from '@/lib/safeHref';

export type IssueChanges = {
    prs: {
        number: number;
        title: string;
        url: string | null;
        state: string;
        truncated: boolean;
    }[];
    files: number;
    lines: number;
    modules: { module: string; files: number; lines: number; tests: number }[];
    tests: string[];
    untested: boolean;
    collisions: {
        pr: { number: number; title: string; url: string | null };
        issues: { identifier: string; title: string }[];
        files: string[];
        count: number;
    }[];
    synced_at: string | null;
    pending: boolean;
};

defineProps<{ changes: IssueChanges }>();

const stateLabel: Record<string, string> = {
    open: 'abierta',
    merged: 'fusionada',
    closed: 'cerrada',
};
</script>

<template>
    <section
        class="mt-6 rounded-xl border border-border p-4"
        data-test="changes-panel"
    >
        <div class="flex flex-wrap items-center gap-2">
            <Waypoints class="size-4 text-muted-foreground" />
            <h3
                class="text-[12px] font-medium tracking-wide text-muted-foreground uppercase"
            >
                Qué tocó
            </h3>
            <span class="text-[12px] text-muted-foreground"
                >{{ changes.files }}
                {{ changes.files === 1 ? 'fichero' : 'ficheros' }} ·
                {{ changes.lines }}
                {{ changes.lines === 1 ? 'línea' : 'líneas' }}</span
            >
            <Link
                href="/changes"
                class="ml-auto text-[12px] text-muted-foreground hover:underline"
                >Mapa de cambios</Link
            >
        </div>

        <p
            v-if="changes.pending"
            class="mt-2 text-[12.5px] text-muted-foreground"
        >
            Leyendo los ficheros de la PR…
        </p>

        <!-- Collisions first: they need someone to coordinate -->
        <div
            v-for="c in changes.collisions"
            :key="c.pr.number"
            class="mt-3 rounded-lg border border-brand/40 p-3 text-[13px]"
        >
            <div class="flex items-center gap-1.5 font-medium text-brand">
                <TriangleAlert class="size-4" /> Choca con
                <a
                    :href="safeHref(c.pr.url)"
                    target="_blank"
                    rel="noopener noreferrer"
                    class="hover:underline"
                    >#{{ c.pr.number }}</a
                >
                <Link
                    v-for="i in c.issues"
                    :key="i.identifier"
                    :href="`/issues/${i.identifier}`"
                    :title="i.title"
                    class="font-mono hover:underline"
                    >{{ i.identifier }}</Link
                >
            </div>
            <div class="mt-1 text-[12px] text-muted-foreground">
                {{ c.count }} {{ c.count === 1 ? 'fichero' : 'ficheros' }} en
                común:
                <code
                    v-for="f in c.files"
                    :key="f"
                    class="mr-1.5 font-mono text-[11.5px] break-all text-foreground"
                    >{{ f }}</code
                >
            </div>
        </div>

        <div
            class="mt-3 flex items-center gap-1.5 text-[13px]"
            :class="
                changes.untested ? 'text-destructive' : 'text-muted-foreground'
            "
        >
            <template v-if="changes.untested">
                <FlaskConicalOff class="size-4" /> Cambia código sin tocar
                ningún test
            </template>
            <template v-else-if="changes.tests.length">
                <FlaskConical class="size-4" />
                {{
                    changes.tests.length === 1
                        ? '1 fichero de test tocado'
                        : `${changes.tests.length} ficheros de test tocados`
                }}
            </template>
        </div>

        <ul class="mt-3 flex flex-wrap gap-1.5">
            <li
                v-for="m in changes.modules"
                :key="m.module"
                class="rounded-full border border-border px-2.5 py-1 text-[12px]"
            >
                <span class="font-mono">{{ m.module }}</span>
                <span class="text-muted-foreground">
                    · {{ m.files }} · {{ m.lines }}
                    {{ m.lines === 1 ? 'línea' : 'líneas' }}</span
                >
            </li>
        </ul>

        <details v-if="changes.tests.length" class="mt-3">
            <summary
                class="cursor-pointer text-[12.5px] text-muted-foreground select-none"
            >
                Tests tocados
            </summary>
            <ul class="mt-1 space-y-0.5 font-mono text-[11.5px]">
                <li v-for="t in changes.tests" :key="t" class="break-all">
                    {{ t }}
                </li>
            </ul>
        </details>

        <div class="mt-3 flex flex-wrap gap-x-4 gap-y-1 text-[12.5px]">
            <a
                v-for="p in changes.prs"
                :key="p.number"
                :href="safeHref(p.url)"
                target="_blank"
                rel="noopener noreferrer"
                class="inline-flex items-center gap-1 text-muted-foreground hover:text-foreground hover:underline"
            >
                <GitPullRequest class="size-3.5" /> #{{ p.number }} ·
                {{ stateLabel[p.state] ?? p.state
                }}{{ p.truncated ? ' · más de 3000 ficheros' : '' }}
            </a>
        </div>
    </section>
</template>
