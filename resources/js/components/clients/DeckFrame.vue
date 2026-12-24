<script setup lang="ts">
import { Presentation } from 'lucide-vue-next';

// The server sends the presentation with its own locked-down policy; the
// sandbox here is the same one, for browsers that only look at the frame.
defineProps<{ url: string; title: string }>();
</script>

<template>
    <div>
        <iframe
            :src="url"
            :title="title"
            sandbox="allow-scripts allow-popups allow-popups-to-escape-sandbox allow-modals"
            allow="fullscreen"
            loading="lazy"
            class="hidden w-full rounded-lg border border-border md:block"
            style="aspect-ratio: 16 / 9.8"
        />
        <a
            :href="url"
            target="_blank"
            rel="noopener"
            class="flex min-h-11 items-center justify-center gap-2 rounded-lg bg-primary px-4 text-[14px] font-medium text-primary-foreground md:hidden"
        >
            <Presentation class="size-4" /> Ver la presentación
        </a>
    </div>
</template>
