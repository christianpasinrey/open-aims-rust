<script setup lang="ts">
import mermaidUrl from 'mermaid/dist/mermaid.min.js?url';
import { computed, defineAsyncComponent, ref } from 'vue';
// By path: the package does not export its browser build.
import chartUrl from '../../../../node_modules/chart.js/dist/chart.umd.min.js?url';

const MarkdownContent = defineAsyncComponent(
    () => import('@/components/repo/MarkdownContent.vue'),
);

const props = defineProps<{
    format: 'md' | 'html';
    content: string | null;
    libs?: string[] | null;
    tooLarge?: boolean;
    downloadUrl?: string | null;
}>();

const fullscreen = ref(false);

const LIB_SRC: Record<string, string> = {
    mermaid: mermaidUrl,
    chart: chartUrl,
};
// Runs right after its lib, before the author's scripts. Both libs draw dark lines and text by
// default, which cannot be seen on the dark page.
const DARK = "matchMedia('(prefers-color-scheme: dark)').matches";
const LIB_INIT: Record<string, string> = {
    mermaid: `mermaid.initialize({startOnLoad:true,theme:${DARK}?'dark':'default'});`,
    chart: `if(${DARK}){Chart.defaults.color='#c9c9c9';Chart.defaults.borderColor='rgba(255,255,255,.15)'}`,
};

function appOrigin(): string {
    return typeof window !== 'undefined' ? window.location.origin : '';
}

const srcdoc = computed<string>(() => {
    if (props.format !== 'html' || !props.content || props.tooLarge) {
        return '';
    }

    const libs = (props.libs ?? []).filter((l) => l in LIB_SRC);
    const base = appOrigin();
    const head = libs
        .map(
            (l) =>
                `<script src="${base}${LIB_SRC[l]}"><\/script><script>${LIB_INIT[l]}<\/script>`,
        )
        .join('');

    const body = props.content;
    const isFullDoc = /^\s*<(!doctype|html)/i.test(body);

    if (isFullDoc) {
        if (/<\/head>/i.test(body)) {
            return body.replace(/<\/head>/i, `${head}</head>`);
        }

        return body.replace(/<body[^>]*>/i, (m) => `${m}${head}`);
    }

    return [
        '<!doctype html><html><head><meta charset="utf-8"><base target="_blank">',
        '<style>:root{color-scheme:light dark}html,body{margin:0;padding:14px 16px;font-family:ui-sans-serif,system-ui,sans-serif;font-size:13px;line-height:1.55}pre,code{font-family:ui-monospace,Menlo,monospace;font-size:12.5px}pre{padding:8px;border-radius:6px;background:rgba(127,127,127,.14);overflow-x:auto}table{border-collapse:collapse}th,td{border:1px solid rgba(127,127,127,.3);padding:4px 8px}img{max-width:100%;height:auto}a{color:#c2552d}</style>',
        head,
        '</head><body>',
        body,
        '</body></html>',
    ].join('');
});
</script>

<template>
    <MarkdownContent
        v-if="format === 'md' && content"
        :source="content"
        :interactive-tasks="false"
        class="px-3 py-2"
    />

    <div
        v-else-if="tooLarge"
        class="px-3 py-3 text-[12.5px] text-muted-foreground"
    >
        El plan es demasiado grande para mostrarlo aquí:
        <a
            v-if="downloadUrl"
            :href="downloadUrl"
            target="_blank"
            rel="noopener noreferrer"
            class="underline"
            >descárgalo</a
        >.
    </div>

    <div v-else-if="format === 'html' && content">
        <div
            class="flex items-center justify-end gap-3 px-3 py-1 text-[11px] text-muted-foreground"
        >
            <button
                type="button"
                class="hover:text-foreground hover:underline"
                @click="fullscreen = true"
            >
                Pantalla completa
            </button>
        </div>
        <iframe
            :srcdoc="srcdoc"
            sandbox="allow-scripts"
            title="Plan"
            class="block w-full border-0"
            style="height: 70vh; min-height: 360px"
        />

        <Teleport to="body">
            <div
                v-if="fullscreen"
                class="fixed inset-0 z-50 flex flex-col bg-background"
            >
                <div
                    class="flex items-center justify-end gap-4 border-b border-border px-4 py-2 text-sm text-muted-foreground"
                >
                    <a
                        v-if="downloadUrl"
                        :href="downloadUrl"
                        target="_blank"
                        rel="noopener noreferrer"
                        class="hover:text-foreground hover:underline"
                        >Abrir original</a
                    >
                    <button
                        type="button"
                        class="hover:text-foreground hover:underline"
                        @click="fullscreen = false"
                    >
                        Cerrar ✕
                    </button>
                </div>
                <iframe
                    :srcdoc="srcdoc"
                    sandbox="allow-scripts"
                    title="Plan (pantalla completa)"
                    class="block h-full w-full flex-1 border-0"
                />
            </div>
        </Teleport>
    </div>

    <div v-else class="px-3 py-3 text-[12.5px] text-muted-foreground">
        Contenido del plan no disponible.
    </div>
</template>
