<script setup lang="ts">
import { Head, Link, router } from '@inertiajs/vue3';
import {
    ArrowLeft,
    ChevronDown,
    ChevronRight,
    File as FileIcon,
    Link as LinkIcon,
    Loader2,
    PanelRightClose,
    PanelRightOpen,
    Paperclip,
    Plus,
    Star,
    Upload,
    X,
} from 'lucide-vue-next';
import { computed, defineAsyncComponent, onMounted, ref, watch } from 'vue';
import { toast } from 'vue-sonner';
import Avatar from '@/components/repo/Avatar.vue';

import CommentComposer from '@/components/repo/issues/CommentComposer.vue';
import AssigneePicker from '@/components/repo/issues/AssigneePicker.vue';
import CyclePicker from '@/components/repo/issues/CyclePicker.vue';
import DueDatePicker from '@/components/repo/issues/DueDatePicker.vue';
import EpicPicker from '@/components/repo/issues/EpicPicker.vue';
import EstimatePicker from '@/components/repo/issues/EstimatePicker.vue';
import InlineDescriptionEditor from '@/components/repo/issues/InlineDescriptionEditor.vue';
import InlineTitleEditor from '@/components/repo/issues/InlineTitleEditor.vue';
import IssueActions from '@/components/repo/issues/IssueActions.vue';
import IssueActivityRow from '@/components/repo/issues/IssueActivityRow.vue';
import LabelsPicker from '@/components/repo/issues/LabelsPicker.vue';
import PriorityPicker from '@/components/repo/issues/PriorityPicker.vue';
import ProjectPicker from '@/components/repo/issues/ProjectPicker.vue';
import StatusPicker from '@/components/repo/issues/StatusPicker.vue';
import type { SupportTicketInfo } from '@/components/repo/issues/SupportTicketPanel.vue';
import SupportTicketPanel from '@/components/repo/issues/SupportTicketPanel.vue';
import StatusIcon from '@/components/repo/StatusIcon.vue';
import type { WorkLink } from '@/components/review/types';
import WorkLinks from '@/components/review/WorkLinks.vue';
import {
    Dialog,
    DialogClose,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Input } from '@/components/ui/input';
import { useFavourites } from '@/composables/useFavourites';
import type { IssueChanges } from '@/components/review/ChangesPanel.vue';
import ChangesPanel from '@/components/review/ChangesPanel.vue';
import type { IssueReview } from '@/components/review/IntentPanel.vue';
import IntentPanel from '@/components/review/IntentPanel.vue';
import QuestionsPanel from '@/components/review/QuestionsPanel.vue';
import { safeHref } from '@/lib/safeHref';
import { ENTITY_COLOR } from '@/lib/palette';
import { relativeTime as relativeTimeAgo } from '@/lib/utils';

// Heavy / non-critical-path components are loaded asynchronously so they stay
// out of the page's static import graph — and therefore out of Vite's asset
// preload `Link` header, which otherwise overflows nginx's proxy header buffer
// and 502s on full page loads (in-app Inertia visits never carry that header).
const MarkdownContent = defineAsyncComponent(
    () => import('@/components/repo/MarkdownContent.vue'),
);
const PlanRenderer = defineAsyncComponent(
    () => import('@/components/repo/PlanRenderer.vue'),
);
const OwnerGraphs = defineAsyncComponent(
    () => import('@/components/repo/graphs/OwnerGraphs.vue'),
);
const GithubLinksPanel = defineAsyncComponent(
    () => import('@/components/repo/github/GithubLinksPanel.vue'),
);
const LinkedPullRequests = defineAsyncComponent(
    () => import('@/components/repo/issues/LinkedPullRequests.vue'),
);

type State = {
    id: number;
    name: string;
    type: string;
    color: string;
    position: number;
};
type Label = { id: number; name: string; color?: string | null };
type User = { id: number; name: string; email: string };
type Cycle = {
    id: number;
    number: number;
    name: string | null;
    starts_at: string | null;
    ends_at: string | null;
};
type Project = {
    id: number;
    name: string;
    slug: string;
    color: string | null;
    icon: string | null;
    has_client?: boolean;
};
type Issue = {
    id: number;
    identifier: string;
    number: number;
    title: string;
    description: string | null;
    client_summary?: string | null;
    git_branch_name: string | null;
    priority: number;
    priority_label: string;
    estimate: number | null;
    due_date: string | null;
    client_sees_due_date?: boolean;
    state: { id: number; name: string; type: string; color: string } | null;
    assignee: User | null;
    creator: User | null;
    project: Project | null;
    cycle: Cycle | null;
    labels: Label[];
    parent: { id?: number; identifier: string; title: string } | null;
    children: Array<{
        id: number;
        identifier: string;
        title: string;
        priority: number;
        state: { name: string; type: string; color: string } | null;
        assignee: { id: number; name: string } | null;
    }>;
    resources: Array<{
        id: number;
        type: 'file' | 'link';
        kind?: WorkLink['kind'];
        is_plan: boolean;
        name: string;
        url: string | null;
        mime_type: string | null;
        size: number | null;
        created_at: string | null;
        creator: { id: number; name: string; email: string } | null;
    }>;
    latest_plan: {
        id: number;
        format: 'md' | 'html';
        name: string;
        url: string | null;
        content_preview: string;
        uploaded_at: string | null;
        libs?: string[] | null;
    } | null;
    latest_plan_content: string | null;
    plan_too_large: boolean;
    completed_at?: string | null;
    canceled_at?: string | null;
    created_at: string | null;
    updated_at: string | null;
};
type LegacyLinkedPullRequest = {
    id: number;
    number: number;
    title: string;
    state: 'open' | 'closed' | 'merged' | string;
    url: string;
    branch_name: string;
    author_login: string | null;
    opened_at: string | null;
    closed_at: string | null;
    merged_at: string | null;
};
type LinkedBranch = {
    id: number;
    name: string;
    head_sha: string | null;
    repo_full_name: string;
    html_url: string | null;
    last_pushed_at: string | null;
    link_id: number;
    auto: boolean;
    linked_at: string | null;
};
type LinkedPullRequest = {
    id: number;
    number: number;
    title: string;
    state: string;
    merged: boolean;
    head_branch_name: string | null;
    html_url: string | null;
    link_id: number;
    auto: boolean;
    linked_at: string | null;
};
type AvailableGithubSource = {
    kind: 'branch' | 'pull_request';
    id: number;
    label: string;
    sublabel: string;
};
type Comment = {
    id: number;
    body: string;
    user: User | null;
    created_at: string | null;
    edited_at: string | null;
    visibility?: 'internal' | 'client';
    from_client?: boolean;
};

type ActivityActor = { id: number; name: string; email: string };
type Activity = {
    id: number;
    kind: string;
    payload: Record<string, unknown> | null;
    occurred_at: string | null;
    actor: ActivityActor | null;
};
type RelationStub = {
    identifier: string;
    title: string;
    state: { name: string; type: string; color: string } | null;
};
type Relations = {
    blocks: RelationStub[];
    blocked_by: RelationStub[];
    related: RelationStub[];
    duplicate_of: RelationStub[];
};

const props = defineProps<{
    team: { id: number; name: string; key: string; color: string | null };
    issue: Issue;
    parent_candidates?: Array<{
        id: number;
        identifier: string;
        title: string;
    }>;
    comments: Comment[];
    states: State[];
    cycles: Cycle[];
    labels: Label[];
    projects: Project[];
    priorities: Record<string, string>;
    legacy_linked_pull_requests?: LegacyLinkedPullRequest[];
    linked_branches?: LinkedBranch[];
    linked_pull_requests?: LinkedPullRequest[];
    available_github_sources?: AvailableGithubSource[];
    activities?: Activity[];
    relations?: Relations;
    support_ticket?: SupportTicketInfo | null;
    review?: IssueReview;
    changes?: IssueChanges | null;
}>();

type FeedItem =
    | { kind: 'comment'; id: number; at: string | null; comment: Comment }
    | { kind: 'activity'; id: number; at: string | null; activity: Activity };

const activityFeed = computed<FeedItem[]>(() => {
    const items: FeedItem[] = [];

    for (const c of props.comments ?? []) {
        items.push({ kind: 'comment', id: c.id, at: c.created_at, comment: c });
    }

    for (const a of props.activities ?? []) {
        items.push({
            kind: 'activity',
            id: a.id,
            at: a.occurred_at,
            activity: a,
        });
    }

    items.sort((x, y) => {
        const xt = x.at ? new Date(x.at).getTime() : 0;
        const yt = y.at ? new Date(y.at).getTime() : 0;

        return xt - yt;
    });

    return items;
});

function fmtDate(iso: string | null): string {
    if (!iso) {
        return '—';
    }

    return new Date(iso).toLocaleDateString('es-ES', {
        year: 'numeric',
        month: 'short',
        day: 'numeric',
    });
}
function relativeTime(iso: string | null): string {
    if (!iso) {
        return '';
    }

    const days = (Date.now() - new Date(iso).getTime()) / 86_400_000;

    if (days < 30) {
        return relativeTimeAgo(iso);
    }

    return fmtDate(iso);
}

function dayMs(iso: string): number {
    const [y, m, d] = iso.slice(0, 10).split('-').map(Number);

    return new Date(y!, (m ?? 1) - 1, d ?? 1).getTime();
}

// ─── Favourites ─────────────────────────────────────────────────────────
const { isFavourited, toggle: toggleFavServer } = useFavourites();
const isStarred = computed<boolean>(() =>
    isFavourited('issue', props.issue.id),
);
function toggleStar() {
    toggleFavServer({
        kind: 'issue',
        href: `/issues/${props.issue.identifier}`,
        label: `${props.issue.identifier} ${props.issue.title}`,
        icon: 'Circle',
        color: props.team.color ?? null,
        target_type: 'App\\Modules\\Issues\\Models\\Issue',
        target_id: props.issue.id,
    });
}

// ─── Right rail collapse (per-section + whole rail) ─────────────────────
const RAIL_KEY = 'aims:issue-rail';
const railCollapsed = ref<boolean>(false);
const sectionCollapsed = ref<Record<string, boolean>>({
    properties: false,
    labels: false,
    project: false,
    resources: false,
    github: false,
    relations: false,
});

// Below lg the rail does not fit beside the content: the same button opens
// it as a drawer over the page instead of collapsing it.
const mobileRailOpen = ref<boolean>(false);

watch(
    () => props.issue.identifier,
    () => (mobileRailOpen.value = false),
);

function isNarrow(): boolean {
    return (
        typeof window !== 'undefined' &&
        !window.matchMedia('(min-width: 1024px)').matches
    );
}

function toggleRail() {
    if (isNarrow()) {
        mobileRailOpen.value = !mobileRailOpen.value;

        return;
    }

    railCollapsed.value = !railCollapsed.value;
    persistRailState();
}
function toggleSection(
    key:
        | 'properties'
        | 'labels'
        | 'project'
        | 'resources'
        | 'github'
        | 'relations',
) {
    sectionCollapsed.value = {
        ...sectionCollapsed.value,
        [key]: !sectionCollapsed.value[key],
    };
    persistRailState();
}
function persistRailState() {
    try {
        window.localStorage.setItem(
            RAIL_KEY,
            JSON.stringify({
                collapsed: railCollapsed.value,
                sections: sectionCollapsed.value,
            }),
        );
    } catch {
        // ignore
    }
}

onMounted(() => {
    if (typeof window === 'undefined') {
        return;
    }

    try {
        const raw = window.localStorage.getItem(RAIL_KEY);

        if (!raw) {
            return;
        }

        const parsed = JSON.parse(raw) as {
            collapsed?: boolean;
            sections?: Record<string, boolean>;
        };

        if (typeof parsed.collapsed === 'boolean') {
            railCollapsed.value = parsed.collapsed;
        }

        if (parsed.sections) {
            sectionCollapsed.value = {
                ...sectionCollapsed.value,
                ...parsed.sections,
            };
        }
    } catch {
        // ignore
    }
});

const isOverdue = computed<boolean>(() => {
    const iso = props.issue.due_date;

    if (!iso) {
        return false;
    }

    const target = dayMs(iso);
    const now = new Date();
    const today = new Date(
        now.getFullYear(),
        now.getMonth(),
        now.getDate(),
    ).getTime();
    const completed =
        props.issue.state?.type === 'completed' ||
        props.issue.state?.type === 'canceled';

    return target < today && !completed;
});

// =================================================================
// Resources: upload file or attach link
// =================================================================
const resourceFileInput = ref<HTMLInputElement | null>(null);
const resourceUploading = ref<boolean>(false);

// Plan resources are rendered in their own section above Activity, so
// hide them from the generic Resources list to avoid double-display.
// Links with a purpose (try it, design, document) go at the top of the page.
const workLinks = computed(
    () =>
        (props.issue.resources ?? []).filter(
            (r) => r.type === 'link' && r.kind && r.url,
        ) as unknown as WorkLink[],
);
const nonPlanResources = computed(() =>
    (props.issue.resources ?? []).filter(
        (r) => !r.is_plan && !(r.type === 'link' && r.kind),
    ),
);

const planFormat = computed<'md' | 'html'>(
    () => props.issue.latest_plan?.format ?? 'md',
);
const planUploadedLabel = computed<string | null>(() => {
    const at = props.issue.latest_plan?.uploaded_at;

    if (!at) {
        return null;
    }

    try {
        return new Date(at).toLocaleString('es-ES');
    } catch {
        return at;
    }
});
function pickFile() {
    resourceFileInput.value?.click();
}
function onResourceFile(e: Event) {
    const target = e.target as HTMLInputElement;
    const file = target.files?.[0];

    if (!file) {
        return;
    }

    resourceUploading.value = true;
    router.post(
        `/issues/${props.issue.identifier}/resources`,
        {
            type: 'file',
            file,
            name: file.name,
        },
        {
            preserveScroll: true,
            forceFormData: true,
            onSuccess: () => {
                toast.success(`«${file.name}» subido`);
            },
            onError: (errors) => {
                const first = Object.values(errors)[0];
                toast.error(
                    (first as string | undefined) ??
                        'No se pudo subir el archivo',
                );
            },
            onFinish: () => {
                resourceUploading.value = false;

                if (resourceFileInput.value) {
                    resourceFileInput.value.value = '';
                }
            },
        },
    );
}

const linkDialogOpen = ref<boolean>(false);
const linkForm = ref<{
    name: string;
    url: string;
    kind: '' | 'probar' | 'diseno' | 'documento';
}>({ name: '', url: '', kind: 'probar' });
const linkSubmitting = ref<boolean>(false);
const linkError = ref<string | null>(null);

function openLinkDialog() {
    linkForm.value = { name: '', url: '', kind: 'probar' };
    linkError.value = null;
    linkDialogOpen.value = true;
}
function submitLink() {
    const name = linkForm.value.name.trim();
    const url = linkForm.value.url.trim();

    if (!name || !url) {
        linkError.value = 'El nombre y la URL son obligatorios.';

        return;
    }

    linkSubmitting.value = true;
    router.post(
        `/issues/${props.issue.identifier}/resources`,
        { type: 'link', name, url, kind: linkForm.value.kind || null },
        {
            preserveScroll: true,
            onSuccess: () => {
                linkDialogOpen.value = false;
                toast.success(`«${name}» guardado`);
            },
            onError: (errors) => {
                linkError.value =
                    (Object.values(errors)[0] as string | undefined) ??
                    'No se pudo guardar el enlace.';
            },
            onFinish: () => {
                linkSubmitting.value = false;
            },
        },
    );
}

function deleteResource(id: number, name: string) {
    router.delete(`/issues/${props.issue.identifier}/resources/${id}`, {
        preserveScroll: true,
        onSuccess: () => {
            toast.success(`«${name}» eliminado`);
        },
    });
}

function fmtBytes(bytes: number | null): string {
    if (bytes === null || bytes === undefined) {
        return '';
    }

    if (bytes < 1024) {
        return `${bytes} B`;
    }

    const kb = bytes / 1024;

    if (kb < 1024) {
        return `${kb.toFixed(1)} KB`;
    }

    return `${(kb / 1024).toFixed(1)} MB`;
}
</script>

<template>
    <Head :title="`${issue.identifier} — ${issue.title}`" />

    <div class="flex h-full min-h-0 flex-1 flex-col overflow-hidden">
        <header
            class="flex shrink-0 items-center gap-3 border-b border-border px-4 py-2.5"
        >
            <Link
                :href="
                    issue.project
                        ? `/projects/${issue.project.slug}?tab=issues`
                        : `/issues?team=${team.key}`
                "
                class="text-muted-foreground transition-colors hover:text-foreground"
                :aria-label="
                    issue.project
                        ? `Volver a ${issue.project.name}`
                        : 'Volver a las tareas'
                "
                :title="
                    issue.project
                        ? `Volver a ${issue.project.name}`
                        : 'Volver a las tareas'
                "
            >
                <ArrowLeft class="size-4" />
            </Link>
            <span
                class="flex size-5 items-center justify-center rounded-md text-[10px] font-semibold text-white"
                :style="{ backgroundColor: team.color || ENTITY_COLOR }"
            >
                {{ team.key.charAt(0) }}
            </span>
            <span class="font-mono text-[12px] text-muted-foreground">{{
                issue.identifier
            }}</span>

            <button
                type="button"
                :class="[
                    'transition-colors',
                    isStarred
                        ? 'text-warning hover:text-warning'
                        : 'text-muted-foreground hover:text-foreground',
                ]"
                :aria-label="
                    isStarred ? 'Quitar de favoritos' : 'Añadir a favoritos'
                "
                :title="
                    isStarred ? 'Quitar de favoritos' : 'Añadir a favoritos'
                "
                @click="toggleStar"
            >
                <Star
                    class="size-3.5"
                    :fill="isStarred ? 'currentColor' : 'none'"
                />
            </button>

            <button
                type="button"
                class="ml-auto rounded-md p-1.5 text-muted-foreground hover:bg-accent hover:text-foreground"
                aria-label="Mostrar u ocultar propiedades"
                title="Propiedades"
                @click="toggleRail"
            >
                <component
                    :is="railCollapsed ? PanelRightOpen : PanelRightClose"
                    class="size-3.5"
                />
            </button>
            <IssueActions
                :identifier="issue.identifier"
                :title="issue.title"
                :related="
                    issue.children.map((c) => ({
                        identifier: c.identifier,
                        title: c.title,
                        state: c.state,
                    }))
                "
            />
        </header>

        <div class="flex min-h-0 flex-1">
            <div class="flex min-w-0 flex-1 flex-col overflow-y-auto">
                <div class="mx-auto w-full max-w-3xl px-4 py-5 md:px-8 md:py-8">
                    <InlineTitleEditor
                        :identifier="issue.identifier"
                        :title="issue.title"
                    />

                    <div class="mt-6">
                        <InlineDescriptionEditor
                            :identifier="issue.identifier"
                            :description="issue.description"
                        />
                    </div>

                    <WorkLinks
                        v-if="workLinks.length"
                        :links="workLinks"
                        removable
                        class="mt-5"
                        @remove="(l) => deleteResource(l.id, l.name)"
                    />

                    <QuestionsPanel
                        v-if="review?.questions?.length"
                        :questions="review.questions"
                        :can-answer="review.can_decide"
                    />

                    <!-- What the client sees in the portal (the description stays internal) -->
                    <section
                        v-if="issue.project?.has_client"
                        class="mt-8 rounded-lg border border-dashed border-border px-4 py-3"
                        data-test="client-summary"
                    >
                        <div
                            class="mb-1 text-[12px] font-medium tracking-wide text-muted-foreground uppercase"
                        >
                            Para el cliente
                        </div>
                        <p class="mb-2 text-[12px] text-muted-foreground">
                            Es lo único que el cliente ve de esta tarea en su
                            portal, además del título y el estado.
                        </p>
                        <InlineDescriptionEditor
                            :identifier="issue.identifier"
                            :description="issue.client_summary ?? null"
                            field="client_summary"
                            placeholder="Explica al cliente qué es y en qué punto está…"
                        />
                    </section>

                    <IntentPanel
                        v-if="review"
                        :identifier="issue.identifier"
                        :review="review"
                    />

                    <ChangesPanel v-if="changes" :changes="changes" />

                    <!-- Plan (uploaded by Claude via MCP) -->
                    <section class="mt-10">
                        <div
                            class="mb-3 flex items-center justify-between gap-2 text-[12px] font-medium tracking-wide text-muted-foreground uppercase"
                        >
                            <span>Plan</span>
                            <span
                                v-if="issue.latest_plan"
                                class="inline-flex items-center gap-1 rounded border border-border bg-card px-1.5 py-0.5 text-[10px] tracking-normal text-muted-foreground normal-case"
                                :title="
                                    planUploadedLabel
                                        ? `Subido el ${planUploadedLabel}`
                                        : undefined
                                "
                            >
                                {{
                                    planFormat === 'html' ? 'HTML' : 'Markdown'
                                }}
                            </span>
                        </div>

                        <div
                            v-if="!issue.latest_plan"
                            class="rounded-md border border-dashed border-border px-3 py-3 text-[12.5px] text-muted-foreground"
                        >
                            Aún no hay ningún plan adjunto. Claude sube los
                            planes por MCP.
                        </div>

                        <div
                            v-else
                            class="overflow-hidden rounded-md border border-border bg-card"
                        >
                            <div
                                class="flex items-center justify-between gap-2 border-b border-border px-3 py-1.5 text-[12px] text-muted-foreground"
                            >
                                <span class="inline-flex items-center gap-1.5">
                                    <FileIcon class="size-3.5" />
                                    <span class="truncate">{{
                                        issue.latest_plan.name
                                    }}</span>
                                </span>
                                <a
                                    v-if="issue.latest_plan.url"
                                    :href="issue.latest_plan.url"
                                    target="_blank"
                                    rel="noopener noreferrer"
                                    class="text-[11.5px] hover:text-foreground hover:underline"
                                >
                                    Descargar
                                </a>
                            </div>

                            <PlanRenderer
                                :format="planFormat"
                                :content="issue.latest_plan_content"
                                :libs="issue.latest_plan?.libs ?? null"
                                :too-large="issue.plan_too_large"
                                :download-url="issue.latest_plan?.url ?? null"
                            />
                        </div>
                    </section>

                    <!-- Graphs (attached by Claude via MCP) -->
                    <OwnerGraphs
                        class="mt-10 block"
                        owner-type="issue"
                        :owner-id="issue.id"
                        map-href="/map"
                        :prompt-target="`la tarea ${issue.identifier}`"
                    />

                    <section class="mt-10">
                        <h2
                            class="mb-3 text-[12px] font-medium tracking-wide text-muted-foreground uppercase"
                        >
                            Actividad
                        </h2>
                        <div
                            v-if="!activityFeed.length"
                            class="text-[13px] text-muted-foreground"
                        >
                            Aún no hay actividad.
                        </div>
                        <ul v-else class="flex flex-col">
                            <template
                                v-for="item in activityFeed"
                                :key="`${item.kind}-${item.id}`"
                            >
                                <li
                                    v-if="item.kind === 'comment'"
                                    class="my-1 rounded-md border border-border bg-card p-3"
                                >
                                    <div
                                        class="flex items-center gap-2 text-[12px]"
                                    >
                                        <Avatar
                                            v-if="item.comment.user"
                                            :name="item.comment.user.name"
                                            :email="item.comment.user.email"
                                            :size="20"
                                        />
                                        <span
                                            class="font-medium text-foreground"
                                            >{{
                                                item.comment.user?.name ??
                                                'Desconocido'
                                            }}</span
                                        >
                                        <span class="text-muted-foreground">{{
                                            relativeTime(
                                                item.comment.created_at,
                                            )
                                        }}</span>
                                        <span
                                            v-if="item.comment.from_client"
                                            class="ml-auto rounded bg-primary/10 px-1.5 py-0.5 text-[11px] text-primary"
                                            >Del cliente</span
                                        >
                                        <span
                                            v-else-if="
                                                item.comment.visibility ===
                                                'client'
                                            "
                                            class="ml-auto rounded bg-muted px-1.5 py-0.5 text-[11px] text-muted-foreground"
                                            >Visible para el cliente</span
                                        >
                                    </div>
                                    <MarkdownContent
                                        :source="item.comment.body"
                                        class="mt-2"
                                    />
                                </li>
                                <IssueActivityRow
                                    v-else
                                    :activity="item.activity"
                                />
                            </template>
                        </ul>
                    </section>
                    <CommentComposer
                        :identifier="issue.identifier"
                        :has-client="issue.project?.has_client ?? false"
                    />
                </div>
            </div>

            <div
                v-if="mobileRailOpen"
                class="fixed inset-0 z-40 bg-black/40 lg:hidden"
                aria-hidden="true"
                @click="mobileRailOpen = false"
            />
            <aside
                v-if="!railCollapsed || mobileRailOpen"
                class="w-[300px] shrink-0 overflow-y-auto border-l border-border px-3 py-3"
                :class="
                    mobileRailOpen
                        ? 'fixed inset-y-0 right-0 z-50 block w-[88vw] max-w-[340px] bg-background shadow-2xl lg:static lg:w-[300px] lg:max-w-none lg:bg-background/40 lg:shadow-none'
                        : 'hidden bg-background/40 lg:block'
                "
            >
                <div class="space-y-2">
                    <SupportTicketPanel
                        v-if="support_ticket"
                        :ticket="support_ticket"
                    />
                    <!-- Properties -->
                    <section
                        class="rounded-lg border border-border/60 bg-card/40 px-3 py-2.5"
                    >
                        <button
                            type="button"
                            class="flex w-full items-center gap-1 text-[11px] font-medium tracking-wide text-muted-foreground uppercase hover:text-foreground"
                            :aria-expanded="!sectionCollapsed.properties"
                            @click="toggleSection('properties')"
                        >
                            <span>Propiedades</span>
                            <component
                                :is="
                                    sectionCollapsed.properties
                                        ? ChevronRight
                                        : ChevronDown
                                "
                                class="size-3 opacity-60"
                            />
                        </button>
                        <div
                            v-show="!sectionCollapsed.properties"
                            class="mt-1.5 flex flex-col gap-0.5"
                        >
                            <StatusPicker
                                :identifier="issue.identifier"
                                :states="states"
                                :current="issue.state"
                            />
                            <PriorityPicker
                                :identifier="issue.identifier"
                                :current="issue.priority"
                                :current-label="issue.priority_label"
                                :priorities="priorities"
                            />
                            <AssigneePicker
                                :identifier="issue.identifier"
                                :current="issue.assignee"
                            />
                            <CyclePicker
                                :identifier="issue.identifier"
                                :cycles="cycles"
                                :current="issue.cycle"
                            />
                            <DueDatePicker
                                :identifier="issue.identifier"
                                :current="issue.due_date"
                                :overdue="isOverdue"
                                :client-sees="issue.client_sees_due_date"
                            />
                            <EstimatePicker
                                :identifier="issue.identifier"
                                :current="issue.estimate"
                            />
                            <EpicPicker
                                :identifier="issue.identifier"
                                :current="issue.parent"
                                :candidates="parent_candidates ?? []"
                            />
                        </div>
                    </section>

                    <!-- Labels -->
                    <section
                        class="rounded-lg border border-border/60 bg-card/40 px-3 py-2.5"
                    >
                        <button
                            type="button"
                            class="flex w-full items-center gap-1 text-[11px] font-medium tracking-wide text-muted-foreground uppercase hover:text-foreground"
                            :aria-expanded="!sectionCollapsed.labels"
                            @click="toggleSection('labels')"
                        >
                            <span>Etiquetas</span>
                            <component
                                :is="
                                    sectionCollapsed.labels
                                        ? ChevronRight
                                        : ChevronDown
                                "
                                class="size-3 opacity-60"
                            />
                        </button>
                        <div v-show="!sectionCollapsed.labels" class="mt-1.5">
                            <LabelsPicker
                                :identifier="issue.identifier"
                                :labels="labels"
                                :current="issue.labels"
                            />
                        </div>
                    </section>

                    <!-- Project -->
                    <section
                        class="rounded-lg border border-border/60 bg-card/40 px-3 py-2.5"
                    >
                        <button
                            type="button"
                            class="flex w-full items-center gap-1 text-[11px] font-medium tracking-wide text-muted-foreground uppercase hover:text-foreground"
                            :aria-expanded="!sectionCollapsed.project"
                            @click="toggleSection('project')"
                        >
                            <span>Proyecto</span>
                            <component
                                :is="
                                    sectionCollapsed.project
                                        ? ChevronRight
                                        : ChevronDown
                                "
                                class="size-3 opacity-60"
                            />
                        </button>
                        <div v-show="!sectionCollapsed.project" class="mt-1.5">
                            <ProjectPicker
                                :identifier="issue.identifier"
                                :projects="projects"
                                :current="issue.project"
                            />
                        </div>
                    </section>

                    <!-- Resources -->
                    <section
                        class="rounded-lg border border-border/60 bg-card/40 px-3 py-2.5"
                    >
                        <button
                            type="button"
                            class="flex w-full items-center gap-1 text-[11px] font-medium tracking-wide text-muted-foreground uppercase hover:text-foreground"
                            :aria-expanded="!sectionCollapsed.resources"
                            @click="toggleSection('resources')"
                        >
                            <span>Recursos</span>
                            <component
                                :is="
                                    sectionCollapsed.resources
                                        ? ChevronRight
                                        : ChevronDown
                                "
                                class="size-3 opacity-60"
                            />
                        </button>
                        <div
                            v-show="!sectionCollapsed.resources"
                            class="mt-1.5"
                        >
                            <input
                                ref="resourceFileInput"
                                type="file"
                                class="hidden"
                                @change="onResourceFile"
                            />
                            <ul
                                v-if="nonPlanResources.length"
                                class="mb-2 divide-y divide-border rounded-md border border-border"
                            >
                                <li
                                    v-for="r in nonPlanResources"
                                    :key="r.id"
                                    class="group grid grid-cols-[auto_1fr_auto_auto] items-center gap-2 px-2.5 py-1.5"
                                >
                                    <component
                                        :is="
                                            r.type === 'link'
                                                ? LinkIcon
                                                : r.mime_type?.startsWith(
                                                        'image/',
                                                    )
                                                  ? Paperclip
                                                  : FileIcon
                                        "
                                        class="size-3.5 text-muted-foreground"
                                    />
                                    <a
                                        v-if="safeHref(r.url)"
                                        :href="safeHref(r.url)"
                                        target="_blank"
                                        rel="noopener noreferrer"
                                        class="min-w-0 truncate text-[13px] text-foreground hover:underline"
                                        :title="r.name"
                                    >
                                        {{ r.name }}
                                    </a>
                                    <span
                                        v-else
                                        class="min-w-0 truncate text-[13px] text-muted-foreground"
                                    >
                                        {{ r.name }}
                                    </span>
                                    <span
                                        v-if="r.size"
                                        class="text-[10.5px] text-muted-foreground tabular-nums"
                                    >
                                        {{ fmtBytes(r.size) }}
                                    </span>
                                    <span v-else></span>
                                    <button
                                        type="button"
                                        class="rounded p-0.5 text-muted-foreground opacity-0 transition-opacity group-hover:opacity-100 hover:bg-accent hover:text-destructive"
                                        :aria-label="`Quitar ${r.name}`"
                                        :title="`Quitar ${r.name}`"
                                        @click="deleteResource(r.id, r.name)"
                                    >
                                        <X class="size-3.5" />
                                    </button>
                                </li>
                            </ul>
                            <DropdownMenu>
                                <DropdownMenuTrigger as-child>
                                    <button
                                        type="button"
                                        :disabled="resourceUploading"
                                        class="flex w-full items-center gap-2 rounded-md border border-dashed border-border px-3 py-2 text-[13px] text-muted-foreground transition-colors hover:bg-accent/40 hover:text-foreground disabled:opacity-50"
                                    >
                                        <Loader2
                                            v-if="resourceUploading"
                                            class="size-3.5 animate-spin"
                                        />
                                        <Plus v-else class="size-3.5" />
                                        {{
                                            resourceUploading
                                                ? 'Subiendo…'
                                                : 'Añadir documento o enlace…'
                                        }}
                                    </button>
                                </DropdownMenuTrigger>
                                <DropdownMenuContent align="start" class="w-52">
                                    <DropdownMenuItem @select="pickFile">
                                        <Upload class="size-3.5" />
                                        Subir archivo
                                    </DropdownMenuItem>
                                    <DropdownMenuItem @select="openLinkDialog">
                                        <LinkIcon class="size-3.5" />
                                        Añadir enlace
                                    </DropdownMenuItem>
                                </DropdownMenuContent>
                            </DropdownMenu>
                        </div>
                    </section>

                    <!-- Linked branches & PRs -->
                    <section
                        class="rounded-lg border border-border/60 bg-card/40 px-3 py-2.5"
                    >
                        <button
                            type="button"
                            class="flex w-full items-center gap-1 text-[11px] font-medium tracking-wide text-muted-foreground uppercase hover:text-foreground"
                            :aria-expanded="!sectionCollapsed.github"
                            @click="toggleSection('github')"
                        >
                            <span>Ramas y PR vinculadas</span>
                            <component
                                :is="
                                    sectionCollapsed.github
                                        ? ChevronRight
                                        : ChevronDown
                                "
                                class="size-3 opacity-60"
                            />
                        </button>
                        <div v-show="!sectionCollapsed.github" class="mt-1.5">
                            <GithubLinksPanel
                                linkable-type="issue"
                                :linkable-id="issue.id"
                                :branches="linked_branches ?? []"
                                :pull-requests="linked_pull_requests ?? []"
                                :available="available_github_sources ?? []"
                            />
                        </div>
                    </section>

                    <!-- Relations -->
                    <section
                        v-if="
                            issue.parent ||
                            issue.children.length ||
                            (legacy_linked_pull_requests &&
                                legacy_linked_pull_requests.length) ||
                            issue.git_branch_name
                        "
                        class="rounded-lg border border-border/60 bg-card/40 px-3 py-2.5"
                    >
                        <button
                            type="button"
                            class="flex w-full items-center gap-1 text-[11px] font-medium tracking-wide text-muted-foreground uppercase hover:text-foreground"
                            :aria-expanded="!sectionCollapsed.relations"
                            @click="toggleSection('relations')"
                        >
                            <span>Relaciones</span>
                            <component
                                :is="
                                    sectionCollapsed.relations
                                        ? ChevronRight
                                        : ChevronDown
                                "
                                class="size-3 opacity-60"
                            />
                        </button>

                        <div
                            v-show="!sectionCollapsed.relations"
                            class="mt-2 space-y-3"
                        >
                            <div v-if="issue.parent">
                                <div
                                    class="mb-1 text-[10px] font-medium tracking-wide text-muted-foreground uppercase"
                                >
                                    Subtarea de
                                </div>
                                <Link
                                    :href="`/issues/${issue.parent.identifier}`"
                                    class="flex items-center gap-2 rounded px-1 py-1 text-[13px] text-foreground hover:bg-accent/60"
                                >
                                    <StatusIcon type="unstarted" />
                                    <span
                                        class="font-mono text-[11px] text-muted-foreground"
                                        >{{ issue.parent.identifier }}</span
                                    >
                                    <span class="min-w-0 flex-1 truncate">{{
                                        issue.parent.title
                                    }}</span>
                                </Link>
                            </div>

                            <div v-if="issue.children.length">
                                <div
                                    class="mb-1 text-[10px] font-medium tracking-wide text-muted-foreground uppercase"
                                >
                                    Subtareas
                                </div>
                                <ul class="flex flex-col">
                                    <li
                                        v-for="child in issue.children"
                                        :key="child.id"
                                    >
                                        <Link
                                            :href="`/issues/${child.identifier}`"
                                            class="flex items-center gap-2 rounded px-1 py-1 text-[13px] text-foreground hover:bg-accent/60"
                                        >
                                            <StatusIcon
                                                :type="
                                                    child.state?.type ??
                                                    'unstarted'
                                                "
                                                :color="child.state?.color"
                                            />
                                            <span
                                                class="font-mono text-[11px] text-muted-foreground"
                                                >{{ child.identifier }}</span
                                            >
                                            <span
                                                class="min-w-0 flex-1 truncate"
                                                >{{ child.title }}</span
                                            >
                                        </Link>
                                    </li>
                                </ul>
                            </div>

                            <LinkedPullRequests
                                :pull-requests="
                                    legacy_linked_pull_requests ?? []
                                "
                                :branch-name="issue.git_branch_name"
                            />
                        </div>
                    </section>
                </div>
            </aside>
        </div>

        <!-- Add link dialog -->
        <Dialog v-model:open="linkDialogOpen">
            <DialogContent class="sm:max-w-[460px]">
                <DialogHeader>
                    <DialogTitle>Añadir enlace</DialogTitle>
                    <DialogDescription>
                        Guarda una URL externa junto a esta tarea.
                    </DialogDescription>
                </DialogHeader>
                <form class="space-y-4" @submit.prevent="submitLink">
                    <div class="space-y-1">
                        <label
                            class="text-[12px] font-medium text-foreground"
                            for="issue-link-name"
                            >Nombre</label
                        >
                        <Input
                            id="issue-link-name"
                            v-model="linkForm.name"
                            type="text"
                            placeholder="p. ej., Especificación de diseño"
                            class="h-8 text-[13px]"
                            autofocus
                        />
                    </div>
                    <div class="space-y-1">
                        <label
                            class="text-[12px] font-medium text-foreground"
                            for="issue-link-url"
                            >URL</label
                        >
                        <Input
                            id="issue-link-url"
                            v-model="linkForm.url"
                            type="url"
                            placeholder="https://…"
                            class="h-8 text-[13px]"
                        />
                    </div>
                    <div class="space-y-1">
                        <label
                            class="text-[12px] font-medium text-foreground"
                            for="issue-link-kind"
                            >Para qué es</label
                        >
                        <select
                            id="issue-link-kind"
                            v-model="linkForm.kind"
                            class="h-8 w-full rounded-md border border-input bg-background px-2 text-[13px]"
                        >
                            <option value="probar">Para probar</option>
                            <option value="diseno">Diseño</option>
                            <option value="documento">Documento</option>
                            <option value="">Otro enlace</option>
                        </select>
                    </div>
                    <p v-if="linkError" class="text-[12px] text-destructive">
                        {{ linkError }}
                    </p>
                    <DialogFooter>
                        <DialogClose
                            class="rounded-md px-3 py-1.5 text-[13px] text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
                        >
                            Cancelar
                        </DialogClose>
                        <button
                            type="submit"
                            :disabled="linkSubmitting"
                            class="inline-flex items-center gap-1.5 rounded-md bg-foreground px-3 py-1.5 text-[13px] font-medium text-background hover:opacity-90 disabled:opacity-50"
                        >
                            <Loader2
                                v-if="linkSubmitting"
                                class="size-3.5 animate-spin"
                            />
                            {{
                                linkSubmitting ? 'Guardando…' : 'Guardar enlace'
                            }}
                        </button>
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>
    </div>
</template>
