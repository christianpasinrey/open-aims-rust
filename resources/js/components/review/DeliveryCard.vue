<script setup lang="ts">
import { router, useForm } from '@inertiajs/vue3';
import {
    Bot,
    Check,
    CircleCheck,
    CircleX,
    ExternalLink,
    ImagePlus,
    Share2,
    Undo2,
} from 'lucide-vue-next';
import { ref } from 'vue';
import { Button } from '@/components/ui/button';
import { safeHref } from '@/lib/safeHref';
import MediaGallery from './MediaGallery.vue';
import type { Delivery } from './types';

const props = withDefaults(
    defineProps<{
        delivery: Delivery;
        canDecide?: boolean;
        compact?: boolean;
    }>(),
    { canDecide: false, compact: false },
);

const returning = ref(false);
const returnForm = useForm({ feedback: '' });
const approveForm = useForm({ note: '' });
const fileInput = ref<HTMLInputElement | null>(null);
const uploading = ref(false);

const statusLabel: Record<Delivery['status'], string> = {
    submitted: 'Por revisar',
    approved: 'Aprobada',
    returned: 'Devuelta',
    superseded: 'Sustituida',
};

function approve() {
    approveForm.post(`/deliveries/${props.delivery.id}/approve`, {
        preserveScroll: true,
    });
}

function sendBack() {
    returnForm.post(`/deliveries/${props.delivery.id}/return`, {
        preserveScroll: true,
        onSuccess: () => {
            returning.value = false;
            returnForm.reset();
        },
    });
}

function toggleShare() {
    router.post(
        `/deliveries/${props.delivery.id}/share`,
        { shared: !props.delivery.shared_with_client },
        { preserveScroll: true },
    );
}

function upload(e: Event) {
    const file = (e.target as HTMLInputElement).files?.[0];

    if (!file) {
        return;
    }

    uploading.value = true;
    router.post(
        `/deliveries/${props.delivery.id}/media`,
        { file },
        {
            forceFormData: true,
            preserveScroll: true,
            onFinish: () => {
                uploading.value = false;

                if (fileInput.value) {
                    fileInput.value.value = '';
                }
            },
        },
    );
}

function ago(iso: string | null): string {
    if (!iso) {
        return '';
    }

    const m = Math.floor((Date.now() - new Date(iso).getTime()) / 60000);

    if (m < 60) {
        return `hace ${Math.max(m, 1)} min`;
    }

    const h = Math.floor(m / 60);

    return h < 24 ? `hace ${h} h` : `hace ${Math.floor(h / 24)} d`;
}
</script>

<template>
    <div class="space-y-3">
        <div
            class="flex flex-wrap items-center gap-x-2 gap-y-1 text-[12px] text-muted-foreground"
        >
            <span
                class="rounded px-1.5 py-0.5 text-[11px] font-medium"
                :class="{
                    'bg-warning/15 text-warning':
                        delivery.status === 'submitted',
                    'bg-success/15 text-success':
                        delivery.status === 'approved',
                    'bg-destructive/15 text-destructive':
                        delivery.status === 'returned',
                    'bg-muted': delivery.status === 'superseded',
                }"
                >{{ statusLabel[delivery.status] }}</span
            >
            <span v-if="delivery.submitted_by" class="flex items-center gap-1">
                <Bot v-if="delivery.submitted_by.is_agent" class="size-3" />
                {{ delivery.submitted_by.name }}
            </span>
            <span>· {{ ago(delivery.submitted_at) }}</span>
            <span v-if="delivery.shared_with_client" class="text-info"
                >· la ve el cliente</span
            >
            <span
                v-if="delivery.client_verdict"
                class="font-medium"
                :class="
                    delivery.client_verdict === 'approved'
                        ? 'text-success'
                        : 'text-destructive'
                "
                >· cliente:
                {{
                    delivery.client_verdict === 'approved'
                        ? 'le parece bien'
                        : 'pide cambios'
                }}</span
            >
        </div>

        <p
            class="text-[13.5px] leading-relaxed whitespace-pre-line"
            :class="compact ? 'line-clamp-4' : ''"
        >
            {{ delivery.summary }}
        </p>

        <a
            v-if="safeHref(delivery.preview_url)"
            :href="safeHref(delivery.preview_url)"
            target="_blank"
            rel="noopener noreferrer"
            class="inline-flex min-h-10 items-center gap-1.5 rounded-lg border border-border px-3 text-[13px] font-medium hover:bg-accent"
        >
            <ExternalLink class="size-3.5" /> Probarlo
        </a>

        <ul v-if="delivery.evidence.length" class="space-y-1.5">
            <li
                v-for="e in delivery.evidence"
                :key="e.criterion_id"
                class="flex gap-2 text-[13px]"
            >
                <CircleCheck
                    v-if="e.met"
                    class="mt-0.5 size-4 shrink-0 text-success"
                />
                <CircleX
                    v-else
                    class="mt-0.5 size-4 shrink-0 text-destructive"
                />
                <div class="min-w-0">
                    <div>{{ e.criterion }}</div>
                    <div
                        v-if="e.note"
                        class="text-[12px] whitespace-pre-line text-muted-foreground"
                    >
                        {{ e.note }}
                    </div>
                </div>
            </li>
        </ul>

        <MediaGallery :media="delivery.media" />

        <p
            v-if="delivery.feedback && delivery.status !== 'submitted'"
            class="rounded-md bg-muted/50 px-3 py-2 text-[12.5px]"
        >
            <span class="font-medium">{{ delivery.decided_by }}:</span>
            {{ delivery.feedback }}
        </p>

        <div
            v-if="canDecide && delivery.status === 'submitted'"
            class="space-y-2 border-t border-border pt-3"
        >
            <div v-if="!returning" class="flex flex-wrap gap-2">
                <Button
                    class="h-10"
                    :disabled="approveForm.processing"
                    @click="approve"
                >
                    <Check class="size-4" /> Aprobar
                </Button>
                <Button
                    variant="outline"
                    class="h-10"
                    @click="returning = true"
                >
                    <Undo2 class="size-4" /> Devolver
                </Button>
                <Button
                    variant="ghost"
                    class="h-10"
                    :disabled="uploading"
                    @click="fileInput?.click()"
                >
                    <ImagePlus class="size-4" />
                    {{ uploading ? 'Subiendo…' : 'Añadir captura o vídeo' }}
                </Button>
                <Button variant="ghost" class="h-10" @click="toggleShare">
                    <Share2 class="size-4" />
                    {{
                        delivery.shared_with_client
                            ? 'Ocultar al cliente'
                            : 'Enseñar al cliente'
                    }}
                </Button>
                <input
                    ref="fileInput"
                    type="file"
                    accept="image/png,image/jpeg,image/webp,image/gif,video/mp4,video/webm,video/quicktime"
                    class="hidden"
                    @change="upload"
                />
            </div>
            <form v-else class="space-y-2" @submit.prevent="sendBack">
                <textarea
                    v-model="returnForm.feedback"
                    rows="3"
                    required
                    placeholder="Qué cambiar. Lo recibe quien la hizo y vuelve a su cola."
                    class="w-full rounded-md border border-input bg-background px-3 py-2 text-[14px]"
                />
                <p
                    v-if="returnForm.errors.feedback"
                    class="text-[12px] text-destructive"
                >
                    {{ returnForm.errors.feedback }}
                </p>
                <div class="flex gap-2">
                    <Button
                        type="submit"
                        class="h-10"
                        :disabled="returnForm.processing"
                        >Devolver</Button
                    >
                    <Button
                        type="button"
                        variant="ghost"
                        class="h-10"
                        @click="returning = false"
                        >Cancelar</Button
                    >
                </div>
            </form>
        </div>
    </div>
</template>
