<script setup lang="ts">
import { computed } from 'vue';
import Avatar from '@/components/repo/Avatar.vue';

type Actor = { id: number; name: string; email: string };
type Activity = {
    id: number;
    kind: string;
    payload: Record<string, unknown> | null;
    occurred_at: string | null;
    actor: Actor | null;
};

const props = defineProps<{ activity: Activity }>();

function relativeTime(iso: string | null): string {
    if (!iso) {
        return '';
    }
    const d = new Date(iso).getTime();
    const diff = Math.max(0, Date.now() - d);
    const m = Math.floor(diff / 60000);
    if (m < 1) return 'ahora mismo';
    if (m < 60) return `hace ${m} min`;
    const h = Math.floor(m / 60);
    if (h < 24) return `hace ${h} h`;
    const days = Math.floor(h / 24);
    if (days < 30) return `hace ${days} d`;
    const months = Math.floor(days / 30);
    if (months < 12) return `hace ${months} meses`;
    return `hace ${Math.floor(months / 12)} años`;
}

function payloadString(key: string): string | undefined {
    const v = props.activity.payload?.[key];
    return typeof v === 'string' ? v : undefined;
}

const actorName = computed(() => props.activity.actor?.name ?? 'Alguien');

const STATE_LABELS: Record<string, string> = {
    backlog: 'Backlog',
    planned: 'Planificado',
    started: 'En curso',
    paused: 'En pausa',
    completed: 'Completado',
    canceled: 'Cancelado',
};
function stateLabel(key: string | undefined): string {
    if (!key) return '—';
    return STATE_LABELS[key] ?? key;
}
</script>

<template>
    <li
        class="flex items-start gap-2 py-1.5 text-[12.5px] text-muted-foreground"
    >
        <Avatar
            v-if="activity.actor"
            :name="activity.actor.name"
            :email="activity.actor.email"
            :size="16"
            class="mt-0.5"
        />
        <span
            v-else
            class="mt-1 size-1.5 rounded-full bg-muted"
            aria-hidden="true"
        ></span>

        <div class="min-w-0 flex-1 leading-relaxed">
            <span class="text-foreground">{{ actorName }}</span>

            <template v-if="activity.kind === 'created'">
                <span> creó el proyecto</span>
            </template>

            <template v-else-if="activity.kind === 'name_changed'">
                <span> renombró el proyecto a </span>
                <span class="text-foreground">{{
                    payloadString('to') ?? '—'
                }}</span>
            </template>

            <template v-else-if="activity.kind === 'description_changed'">
                <span> actualizó la descripción</span>
            </template>

            <template v-else-if="activity.kind === 'state_changed'">
                <span> cambió el estado de </span>
                <span class="text-foreground">{{
                    stateLabel(payloadString('from'))
                }}</span>
                <span> a </span>
                <span class="text-foreground">{{
                    stateLabel(payloadString('to'))
                }}</span>
            </template>

            <template v-else-if="activity.kind === 'priority_changed'">
                <span>
                    cambió la prioridad a
                    <span class="text-foreground">{{
                        payloadString('to_label') ?? '—'
                    }}</span>
                </span>
            </template>

            <template v-else-if="activity.kind === 'lead_set'">
                <span>
                    asignó como responsable del proyecto a
                    <span class="text-foreground">{{
                        payloadString('user_name') ?? 'alguien'
                    }}</span>
                </span>
            </template>
            <template v-else-if="activity.kind === 'lead_unset'">
                <span> quitó al responsable del proyecto</span>
            </template>

            <template v-else-if="activity.kind === 'start_date_changed'">
                <span v-if="payloadString('to')">
                    cambió la fecha de inicio a
                    <span class="text-foreground">{{
                        payloadString('to')
                    }}</span>
                </span>
                <span v-else> quitó la fecha de inicio</span>
            </template>
            <template v-else-if="activity.kind === 'target_date_changed'">
                <span v-if="payloadString('to')">
                    cambió la fecha objetivo a
                    <span class="text-foreground">{{
                        payloadString('to')
                    }}</span>
                </span>
                <span v-else> quitó la fecha objetivo</span>
            </template>

            <template v-else-if="activity.kind === 'milestone_added'">
                <span> añadió el hito </span>
                <span class="text-foreground">{{
                    payloadString('milestone_name') ?? '—'
                }}</span>
            </template>

            <template v-else-if="activity.kind === 'milestone_updated'">
                <span> actualizó el hito </span>
                <span class="text-foreground">{{
                    payloadString('milestone_name') ?? '—'
                }}</span>
            </template>

            <template v-else-if="activity.kind === 'milestone_completed'">
                <span> completó el hito </span>
                <span class="text-foreground">{{
                    payloadString('milestone_name') ?? '—'
                }}</span>
            </template>

            <template v-else-if="activity.kind === 'milestone_reopened'">
                <span> reabrió el hito </span>
                <span class="text-foreground">{{
                    payloadString('milestone_name') ?? '—'
                }}</span>
            </template>

            <template v-else-if="activity.kind === 'member_added'">
                <span> añadió a </span>
                <span class="text-foreground">{{
                    payloadString('user_name') ?? 'alguien'
                }}</span>
                <span> como miembro</span>
            </template>
            <template v-else-if="activity.kind === 'member_removed'">
                <span> quitó a </span>
                <span class="text-foreground">{{
                    payloadString('user_name') ?? 'alguien'
                }}</span>
            </template>

            <template
                v-else-if="
                    activity.kind === 'label_added' ||
                    activity.kind === 'label_removed'
                "
            >
                <span>{{
                    activity.kind === 'label_added'
                        ? ' añadió la etiqueta '
                        : ' quitó la etiqueta '
                }}</span>
                <span
                    class="inline-flex items-center gap-1 rounded-full border border-border bg-card px-1.5 py-px text-[11px] text-foreground"
                >
                    <span
                        class="size-1.5 rounded-full"
                        :style="{
                            backgroundColor:
                                payloadString('label_color') ?? '#94a3b8',
                        }"
                    ></span>
                    <span>{{ payloadString('label_name') ?? '—' }}</span>
                </span>
            </template>

            <template v-else-if="activity.kind === 'resource_added'">
                <span> añadió el recurso </span>
                <span class="text-foreground">{{
                    payloadString('resource_name') ?? '—'
                }}</span>
            </template>
            <template v-else-if="activity.kind === 'resource_removed'">
                <span> quitó el recurso </span>
                <span class="text-foreground">{{
                    payloadString('resource_name') ?? '—'
                }}</span>
            </template>

            <template v-else-if="activity.kind === 'trashed'">
                <span> movió el proyecto a la papelera</span>
            </template>
            <template v-else-if="activity.kind === 'restored'">
                <span> restauró el proyecto de la papelera</span>
            </template>

            <template v-else-if="activity.kind === 'branch_linked'">
                <span> vinculó la rama </span>
                <span class="font-mono text-foreground">{{
                    payloadString('branch_name') ?? '—'
                }}</span>
            </template>
            <template v-else-if="activity.kind === 'branch_merged'">
                <span> fusionó </span>
                <span class="font-mono text-foreground">{{
                    payloadString('branch_name') ?? '—'
                }}</span>
                <span v-if="payloadString('base_branch')"> en </span>
                <span
                    v-if="payloadString('base_branch')"
                    class="font-mono text-foreground"
                    >{{ payloadString('base_branch') }}</span
                >
            </template>

            <template v-else>
                <span> {{ activity.kind.replace(/_/g, ' ') }}</span>
            </template>

            <span class="ml-1 text-muted-foreground/80">·</span>
            <span class="ml-1 text-muted-foreground/80">{{
                relativeTime(activity.occurred_at)
            }}</span>
        </div>
    </li>
</template>
