<script setup lang="ts">
import { Link } from '@inertiajs/vue3';
import { computed } from 'vue';
import Avatar from '@/components/repo/Avatar.vue';
import IssueRefHoverCard from '@/components/repo/IssueRefHoverCard.vue';
import StatusIcon from '@/components/repo/StatusIcon.vue';
import { safeHref } from '@/lib/safeHref';
import { relativeTime } from '@/lib/utils';

type Actor = { id: number; name: string; email: string };
type Activity = {
    id: number;
    kind: string;
    payload: Record<string, unknown> | null;
    occurred_at: string | null;
    actor: Actor | null;
};

const props = defineProps<{ activity: Activity }>();

function formatDay(value: string): string {
    const match = /^(\d{4})-(\d{2})-(\d{2})/.exec(value);

    if (!match) {
        return value;
    }

    return new Date(
        Number(match[1]),
        Number(match[2]) - 1,
        Number(match[3]),
    ).toLocaleDateString('es-ES', {
        day: 'numeric',
        month: 'short',
        year: 'numeric',
    });
}

function payloadString(key: string): string | undefined {
    const v = props.activity.payload?.[key];
    return typeof v === 'string' ? v : undefined;
}
function payloadNumber(key: string): number | undefined {
    const v = props.activity.payload?.[key];
    return typeof v === 'number' ? v : undefined;
}
function payloadObject(key: string): Record<string, unknown> | undefined {
    const v = props.activity.payload?.[key];
    return v && typeof v === 'object' && !Array.isArray(v)
        ? (v as Record<string, unknown>)
        : undefined;
}

const actorName = computed(() => props.activity.actor?.name ?? 'Alguien');
const fromState = computed(() => payloadObject('from'));
const toState = computed(() => payloadObject('to'));
const targetIdentifier = computed(() => payloadString('target_identifier'));
const targetTitle = computed(() => payloadString('target_title'));
const relationType = computed(() => payloadString('relation_type'));
const labelName = computed(() => payloadString('label_name'));
const labelColor = computed(() => payloadString('label_color'));
const projectName = computed(() => payloadString('project_name'));
const userName = computed(() => payloadString('user_name'));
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
                <span> creó la tarea</span>
            </template>

            <template v-else-if="activity.kind === 'status_changed'">
                <span> cambió el estado de </span>
                <span class="inline-flex items-center gap-1">
                    <StatusIcon
                        v-if="fromState"
                        :type="(fromState.type as string) ?? 'unstarted'"
                    />
                    <span class="text-foreground">{{
                        fromState?.name ?? '—'
                    }}</span>
                </span>
                <span> a </span>
                <span class="inline-flex items-center gap-1">
                    <StatusIcon
                        v-if="toState"
                        :type="(toState.type as string) ?? 'unstarted'"
                    />
                    <span class="text-foreground">{{
                        toState?.name ?? '—'
                    }}</span>
                </span>
            </template>

            <template v-else-if="activity.kind === 'priority_changed'">
                <span>
                    cambió la prioridad a
                    <span class="text-foreground">{{
                        payloadString('to_label') ?? '—'
                    }}</span></span
                >
            </template>

            <template v-else-if="activity.kind === 'assigned'">
                <span>
                    asignó a
                    <span class="text-foreground">{{
                        userName ?? '—'
                    }}</span></span
                >
            </template>
            <template v-else-if="activity.kind === 'unassigned'">
                <span> quitó el responsable de la tarea</span>
            </template>

            <template v-else-if="activity.kind === 'project_set'">
                <span> añadió la tarea al proyecto </span>
                <Link
                    v-if="payloadString('project_slug')"
                    :href="`/projects/${payloadString('project_slug')}`"
                    class="text-foreground hover:underline"
                    >{{ projectName ?? '—' }}</Link
                >
                <span v-else class="text-foreground">{{
                    projectName ?? '—'
                }}</span>
            </template>
            <template v-else-if="activity.kind === 'project_unset'">
                <span> quitó la tarea de su proyecto</span>
            </template>

            <template v-else-if="activity.kind === 'cycle_set'">
                <span>
                    movió la tarea a
                    <span class="text-foreground">{{
                        payloadString('cycle_name') ?? 'un sprint'
                    }}</span></span
                >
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
                        :style="{ backgroundColor: labelColor ?? '#94a3b8' }"
                    ></span>
                    <span>{{ labelName ?? '—' }}</span>
                </span>
            </template>

            <template v-else-if="activity.kind === 'relation_added'">
                <span> añadió la tarea relacionada </span>
                <IssueRefHoverCard
                    v-if="targetIdentifier"
                    :identifier="targetIdentifier"
                >
                    {{ targetIdentifier }}
                </IssueRefHoverCard>
                <span v-if="relationType === 'blocks'" class="text-foreground">
                    como bloqueante</span
                >
                <span v-if="targetTitle" class="text-muted-foreground">
                    — {{ targetTitle }}</span
                >
            </template>
            <template v-else-if="activity.kind === 'relation_removed'">
                <span> quitó la relación con </span>
                <IssueRefHoverCard
                    v-if="targetIdentifier"
                    :identifier="targetIdentifier"
                />
            </template>

            <template v-else-if="activity.kind === 'mentioned'">
                <span> mencionó a </span>
                <span class="text-foreground"
                    >@{{
                        (
                            activity.payload?.mentioned_user_names as
                                | string[]
                                | undefined
                        )?.[0] ?? 'alguien'
                    }}</span
                >
            </template>

            <template v-else-if="activity.kind === 'title_changed'">
                <span> renombró la tarea a </span>
                <span class="text-foreground">{{
                    payloadString('to') ?? '—'
                }}</span>
            </template>

            <template v-else-if="activity.kind === 'description_changed'">
                <span> actualizó la descripción</span>
            </template>

            <template v-else-if="activity.kind === 'cycle_unset'">
                <span> quitó la tarea de su sprint</span>
            </template>

            <template v-else-if="activity.kind === 'milestone_set'">
                <span>
                    movió la tarea al hito
                    <span class="text-foreground">{{
                        payloadString('milestone_name') ?? 'un hito'
                    }}</span>
                </span>
            </template>

            <template v-else-if="activity.kind === 'milestone_unset'">
                <span> quitó la tarea de su hito</span>
            </template>

            <template v-else-if="activity.kind === 'due_date_changed'">
                <span v-if="payloadString('to')">
                    fijó la fecha límite para el
                    <span class="text-foreground">{{
                        formatDay(payloadString('to') ?? '')
                    }}</span>
                </span>
                <span v-else> quitó la fecha límite</span>
            </template>

            <template v-else-if="activity.kind === 'estimate_changed'">
                <span
                    v-if="
                        payloadNumber('to') !== undefined &&
                        payloadNumber('to') !== 0
                    "
                >
                    fijó la estimación en
                    <span class="text-foreground">{{
                        payloadNumber('to')
                    }}</span>
                </span>
                <span v-else> quitó la estimación</span>
            </template>

            <template v-else-if="activity.kind === 'archived'">
                <span> archivó la tarea</span>
            </template>
            <template v-else-if="activity.kind === 'unarchived'">
                <span> restauró la tarea</span>
            </template>

            <template v-else-if="activity.kind === 'resource_added'">
                <span>
                    {{
                        payloadString('resource_type') === 'link'
                            ? ' añadió el enlace '
                            : ' subió '
                    }}
                </span>
                <a
                    v-if="safeHref(payloadString('resource_url'))"
                    :href="safeHref(payloadString('resource_url'))"
                    target="_blank"
                    rel="noopener noreferrer"
                    class="text-foreground hover:underline"
                    >{{ payloadString('resource_name') ?? '—' }}</a
                >
                <span v-else class="text-foreground">{{
                    payloadString('resource_name') ?? '—'
                }}</span>
            </template>
            <template v-else-if="activity.kind === 'resource_removed'">
                <span>
                    {{
                        payloadString('resource_type') === 'link'
                            ? ' quitó el enlace '
                            : ' quitó el archivo '
                    }}
                </span>
                <span class="text-foreground">{{
                    payloadString('resource_name') ?? '—'
                }}</span>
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
