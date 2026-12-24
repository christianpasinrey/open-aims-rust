<script setup lang="ts">
import { X } from 'lucide-vue-next';
import { ref } from 'vue';
import type { EvidenceMedia } from './types';

defineProps<{ media: EvidenceMedia[] }>();

const open = ref<EvidenceMedia | null>(null);
</script>

<template>
    <div v-if="media.length" class="flex flex-wrap gap-2">
        <button
            v-for="m in media"
            :key="m.id"
            type="button"
            class="group relative size-24 overflow-hidden rounded-lg border border-border bg-muted"
            :title="m.name"
            @click="open = m"
        >
            <img
                v-if="m.kind === 'image'"
                :src="m.url"
                :alt="m.name"
                loading="lazy"
                class="size-full object-cover"
            />
            <video
                v-else
                :src="m.url"
                preload="metadata"
                muted
                playsinline
                class="size-full object-cover"
            />
            <span
                v-if="m.kind === 'video'"
                class="absolute right-1 bottom-1 rounded bg-black/60 px-1 text-[10px] text-white"
                >vídeo</span
            >
        </button>
    </div>

    <Teleport to="body">
        <div
            v-if="open"
            class="fixed inset-0 z-50 flex items-center justify-center bg-black/80 p-4"
            @click.self="open = null"
        >
            <button
                type="button"
                class="absolute top-4 right-4 rounded-full bg-white/10 p-2 text-white"
                aria-label="Cerrar"
                @click="open = null"
            >
                <X class="size-5" />
            </button>
            <figure class="max-h-full max-w-5xl">
                <img
                    v-if="open.kind === 'image'"
                    :src="open.url"
                    :alt="open.name"
                    class="max-h-[85vh] rounded-lg"
                />
                <video
                    v-else
                    :src="open.url"
                    controls
                    autoplay
                    playsinline
                    class="max-h-[85vh] rounded-lg"
                />
                <figcaption class="mt-2 text-center text-[13px] text-white/80">
                    {{ open.name }}
                </figcaption>
            </figure>
        </div>
    </Teleport>
</template>
