<script setup lang="ts">
import { ENTITY_COLOR } from '@/lib/palette';
import { Link, router, usePage } from '@inertiajs/vue3';
import * as LucideIcons from 'lucide-vue-next';
import {
    Briefcase,
    FileText,
    ListOrdered,
    Inbox,
    LayoutGrid,
    CheckCircle2,
    CalendarRange,
    ChevronDown,
    ChevronRight,
    ChevronUp,
    FolderKanban,
    Users,
    Waypoints,
    Search,
    PenSquare,
    Settings,
    UserCircle,
    KeyRound,
    SunMoon,
    Github,
    Terminal,
    LogOut,
    Check,
    Plus,
    MoreHorizontal,
    Network,
    Tag as TagIcon,
    Target,
    Trash2,
    Layers,
    Bot,
    Scale,
    Star,
} from 'lucide-vue-next';
import { favouriteLink } from '@/lib/safeHref';
import {
    computed,
    defineAsyncComponent,
    onBeforeUnmount,
    onMounted,
    ref,
    watch,
} from 'vue';
import AppLogo from '@/components/AppLogo.vue';

const WorkspaceJoinSearch = defineAsyncComponent(
    () => import('@/components/workspace/WorkspaceJoinSearch.vue'),
);
const InvitationsBell = defineAsyncComponent(
    () => import('@/components/InvitationsBell.vue'),
);
import Avatar from '@/components/repo/Avatar.vue';
import TeamIcon from '@/components/repo/TeamIcon.vue';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogHeader,
    DialogTitle,
    DialogDescription,
    DialogFooter,
} from '@/components/ui/dialog';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuLabel,
    DropdownMenuSeparator,
    DropdownMenuSub,
    DropdownMenuSubContent,
    DropdownMenuSubTrigger,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import {
    Sidebar,
    SidebarContent,
    SidebarFooter,
    SidebarGroup,
    SidebarGroupLabel,
    SidebarHeader,
    SidebarMenu,
    SidebarMenuButton,
    SidebarMenuItem,
    SidebarMenuSub,
    SidebarMenuSubButton,
    SidebarMenuSubItem,
} from '@/components/ui/sidebar';
import type { Favourite, FavouriteKind } from '@/composables/useFavourites';
import { resolveEmoji } from '@/lib/emoji';

type WorkspaceTeam = {
    id: number;
    name: string;
    key: string;
    icon?: string | null;
    color?: string | null;
    current_cycle_number?: number | null;
    upcoming_cycle_number?: number | null;
};
type WorkspaceProp = {
    id: number;
    name: string;
    slug: string;
    color?: string | null;
    logo_url?: string | null;
    teams: WorkspaceTeam[];
    favourites?: Favourite[];
};
type UserWorkspace = {
    id: number;
    name: string;
    slug: string;
    color?: string | null;
    logo_url?: string | null;
    role?: string | null;
};

const page = usePage();

type CurrentUser = { id: number; name: string; email: string };
const currentUser = computed<CurrentUser | null>(() => {
    const u = (page.props as { auth?: { user?: CurrentUser | null } }).auth
        ?.user;

    return u ?? null;
});

function signOut() {
    router.post('/logout', {}, { preserveScroll: false });
}

const workspace = computed<WorkspaceProp | null>(() => {
    const ws = (page.props as { workspace?: WorkspaceProp }).workspace;

    return ws ?? null;
});
const userWorkspaces = computed<UserWorkspace[]>(() => {
    const list = (page.props as { user_workspaces?: UserWorkspace[] })
        .user_workspaces;

    return Array.isArray(list) ? list : [];
});
const teams = computed<WorkspaceTeam[]>(() => workspace.value?.teams ?? []);
const favourites = computed<Favourite[]>(
    () => workspace.value?.favourites ?? [],
);

// Resolve a favourite's display icon: emoji shortcode → emoji, lucide name →
// component, falls back to Star.
const KIND_DEFAULT_ICON: Record<FavouriteKind, string> = {
    view: 'Eye',
    issue: 'Circle',
    project: 'FolderKanban',
    cycle: 'CalendarRange',
    inbox: 'Inbox',
    team_view: 'LayoutGrid',
    page: 'Star',
};

type IconMap = Record<string, unknown>;

function favouriteIconComponent(fav: Favourite): unknown | null {
    const raw = fav.icon ?? KIND_DEFAULT_ICON[fav.kind] ?? 'Star';
    const map = LucideIcons as unknown as IconMap;

    if (raw && Object.prototype.hasOwnProperty.call(map, raw)) {
        return map[raw];
    }

    return Star;
}

function favouriteEmoji(fav: Favourite): string | null {
    if (!fav.icon) {
        return null;
    }

    return resolveEmoji(fav.icon);
}

const currentUrl = computed<string>(() => {
    const url = (page as unknown as { url?: string }).url;

    return typeof url === 'string' ? url : '/';
});
const currentPath = computed<string>(
    () => currentUrl.value.split('?')[0] ?? '/',
);
const currentParams = computed<URLSearchParams>(() => {
    const url = currentUrl.value;
    const qIdx = url.indexOf('?');

    return new URLSearchParams(qIdx === -1 ? '' : url.slice(qIdx + 1));
});
const currentTeamParam = computed<string | null>(() => {
    const t = currentParams.value.get('team');

    return t ? t.toUpperCase() : null;
});
const currentAssigneeParam = computed<string | null>(() =>
    currentParams.value.get('assignee'),
);

const onIssuesIndex = computed(() => currentPath.value === '/issues');
const onProjectsIndex = computed(() => currentPath.value === '/projects');
const onCyclesIndex = computed(() => currentPath.value === '/cycles');
const onInitiativesIndex = computed(
    () =>
        currentPath.value === '/initiatives' ||
        currentPath.value.startsWith('/initiatives/'),
);
const onViewsIndex = computed(
    () =>
        currentPath.value === '/views' ||
        currentPath.value.startsWith('/views/'),
);
const isTrashActive = computed(() => currentPath.value === '/trash');
const isInboxActive = computed(() => currentPath.value === '/inbox');
const isMyIssuesActive = computed(
    () => onIssuesIndex.value && currentAssigneeParam.value === 'me',
);
const isProjectsActive = computed(
    () => onProjectsIndex.value && currentTeamParam.value === null,
);
const isInitiativesActive = computed(() => onInitiativesIndex.value);
const isViewsActive = computed(
    () => onViewsIndex.value && currentTeamParam.value === null,
);
const isTeamViewsActive = (key: string) =>
    onViewsIndex.value && currentTeamParam.value === key.toUpperCase();
const isTeamIssuesActive = (key: string) =>
    onIssuesIndex.value && currentTeamParam.value === key.toUpperCase();
const isTeamProjectsActive = (key: string) =>
    onProjectsIndex.value && currentTeamParam.value === key.toUpperCase();
const isTeamCyclesActive = (key: string) =>
    onCyclesIndex.value && currentTeamParam.value === key.toUpperCase();
const isTeamMembersActive = (key: string) =>
    currentPath.value.toUpperCase() === `/TEAMS/${key.toUpperCase()}/MEMBERS`;

// ----- Workspace section toggle (Initiatives / Projects / Views) -----
const workspaceOpen = ref(true);
// ----- Favourites section toggle -----
const favouritesOpen = ref(true);

// ----- Search dialog (Cmd+K / Ctrl+K) -----
const searchOpen = ref(false);
const searchQuery = ref('');
type SearchItem = {
    label: string;
    href: string;
    kind: string;
    color?: string | null;
};
const staticPages: SearchItem[] = [
    { label: 'Bandeja', href: '/inbox', kind: 'Page' },
    { label: 'Para decidir', href: '/decide', kind: 'Page' },
    { label: 'Equipo y agentes', href: '/agents', kind: 'Page' },
    { label: 'Mis tareas', href: '/issues?assignee=me', kind: 'Page' },
    { label: 'Proyectos', href: '/projects', kind: 'Page' },
    { label: 'Clientes', href: '/clients', kind: 'Page' },
    { label: 'Ofertas', href: '/offers', kind: 'Page' },
    { label: 'Plan de desarrollo', href: '/plan', kind: 'Page' },
    { label: 'Grafo global', href: '/map', kind: 'Page' },
    { label: 'Mapa de cambios', href: '/changes', kind: 'Page' },
    { label: 'Sprints', href: '/cycles', kind: 'Page' },
    {
        label: 'Ajustes del espacio de trabajo',
        href: '/workspace/settings',
        kind: 'Page',
    },
    {
        label: 'Miembros del espacio de trabajo',
        href: '/workspace/members',
        kind: 'Page',
    },
    { label: 'Papelera', href: '/trash', kind: 'Page' },
];
const KIND_LABEL: Record<string, string> = {
    Page: 'Página',
    Team: 'Equipo',
};
const searchResults = computed<SearchItem[]>(() => {
    const q = searchQuery.value.trim().toLowerCase();
    const teamItems: SearchItem[] = teams.value.map((t) => ({
        label: t.name,
        href: `/issues?team=${t.key}`,
        kind: 'Team',
        color: t.color ?? null,
    }));
    const pool = [...staticPages, ...teamItems];

    if (!q) {
        return pool.slice(0, 8);
    }

    return pool.filter((it) => it.label.toLowerCase().includes(q)).slice(0, 12);
});
function openSearch() {
    searchQuery.value = '';
    searchOpen.value = true;
}
function gotoSearchItem(item: SearchItem) {
    searchOpen.value = false;
    router.get(item.href);
}
function onKeydown(e: KeyboardEvent) {
    const meta = e.metaKey || e.ctrlKey;

    if (meta && e.key.toLowerCase() === 'k') {
        e.preventDefault();

        if (searchOpen.value) {
            searchOpen.value = false;
        } else {
            openSearch();
        }
    } else if (e.key === 'Escape' && searchOpen.value) {
        searchOpen.value = false;
    }
}
onMounted(() => window.addEventListener('keydown', onKeydown));
onBeforeUnmount(() => window.removeEventListener('keydown', onKeydown));

// ----- New issue dialog -----
const newIssueOpen = ref(false);
const newIssueTitle = ref('');
const newIssueTeam = ref<string>('');
const newIssueSubmitting = ref(false);
const newIssueError = ref<string | null>(null);

watch(newIssueOpen, (open) => {
    if (open) {
        newIssueTitle.value = '';
        newIssueError.value = null;
        // Default to currently selected team in URL, or first team.
        const fromUrl = currentTeamParam.value;
        const fallback = teams.value[0]?.key ?? '';
        newIssueTeam.value = fromUrl ?? fallback;
    }
});

function submitNewIssue() {
    if (newIssueSubmitting.value) {
        return;
    }

    const title = newIssueTitle.value.trim();

    if (!title || !newIssueTeam.value) {
        newIssueError.value = 'El título y el equipo son obligatorios.';

        return;
    }

    newIssueSubmitting.value = true;
    router.post(
        '/issues',
        { title, team_key: newIssueTeam.value },
        {
            preserveScroll: true,
            onFinish: () => {
                newIssueSubmitting.value = false;
            },
            onSuccess: () => {
                newIssueOpen.value = false;
            },
            onError: (errors) => {
                newIssueError.value =
                    Object.values(errors)[0] ??
                    'No se ha podido crear la tarea.';
            },
        },
    );
}

// ----- Workspace switcher actions -----
function switchTo(slug: string) {
    if (workspace.value?.slug === slug) {
        return;
    }

    router.post(
        `/workspace/switch?workspace=${encodeURIComponent(slug)}`,
        {},
        { preserveScroll: false },
    );
}
function logout() {
    router.post('/logout');
}

const appVersion = import.meta.env.VITE_APP_VERSION || 'dev';
const appVersionDate = import.meta.env.VITE_APP_VERSION_DATE || '';
</script>

<template>
    <Sidebar collapsible="icon" variant="inset">
        <SidebarHeader>
            <SidebarMenu>
                <SidebarMenuItem
                    class="flex items-center gap-1 group-data-[collapsible=icon]:flex-col"
                >
                    <DropdownMenu>
                        <DropdownMenuTrigger as-child>
                            <SidebarMenuButton
                                size="lg"
                                class="!h-auto !w-auto data-[state=open]:bg-sidebar-accent"
                            >
                                <AppLogo />
                                <ChevronDown
                                    class="size-3.5 text-muted-foreground"
                                />
                            </SidebarMenuButton>
                        </DropdownMenuTrigger>
                        <DropdownMenuContent
                            class="w-(--reka-dropdown-menu-trigger-width) min-w-64 rounded-lg"
                            align="start"
                            :side-offset="6"
                        >
                            <DropdownMenuItem as-child>
                                <Link
                                    :href="'/workspace/settings'"
                                    class="flex w-full cursor-pointer items-center justify-between"
                                >
                                    <span>Ajustes</span>
                                    <span
                                        class="font-mono text-[11px] text-muted-foreground"
                                        >G luego S</span
                                    >
                                </Link>
                            </DropdownMenuItem>
                            <DropdownMenuItem as-child>
                                <Link
                                    :href="'/workspace/members'"
                                    class="flex w-full cursor-pointer items-center"
                                >
                                    Invitar y gestionar miembros
                                </Link>
                            </DropdownMenuItem>
                            <DropdownMenuSeparator />
                            <DropdownMenuSub>
                                <DropdownMenuSubTrigger
                                    class="flex w-full items-center justify-between"
                                >
                                    <span class="flex items-center gap-2">
                                        <span
                                            >Cambiar de espacio de trabajo</span
                                        >
                                    </span>
                                    <span
                                        class="ml-auto pr-1 font-mono text-[11px] text-muted-foreground"
                                        >O luego W</span
                                    >
                                </DropdownMenuSubTrigger>
                                <DropdownMenuSubContent
                                    class="min-w-64 rounded-lg"
                                >
                                    <DropdownMenuLabel
                                        class="truncate text-[12px] font-normal text-muted-foreground"
                                    >
                                        {{ currentUser?.email ?? '' }}
                                    </DropdownMenuLabel>
                                    <DropdownMenuItem
                                        v-for="ws in userWorkspaces"
                                        :key="ws.id"
                                        class="flex cursor-pointer items-center gap-2"
                                        @click="switchTo(ws.slug)"
                                    >
                                        <span
                                            v-if="!ws.logo_url"
                                            aria-hidden="true"
                                            class="flex size-5 shrink-0 items-center justify-center rounded-full text-[9.5px] font-semibold tracking-tight text-white uppercase"
                                            :style="{
                                                backgroundColor:
                                                    ws.color || ENTITY_COLOR,
                                            }"
                                        >
                                            {{
                                                ws.name
                                                    .replace(/\s+/g, '')
                                                    .slice(0, 2)
                                                    .toUpperCase()
                                            }}
                                        </span>
                                        <img
                                            v-else
                                            :src="ws.logo_url"
                                            :alt="ws.name"
                                            class="size-5 shrink-0 rounded-full object-cover"
                                        />
                                        <span
                                            class="min-w-0 flex-1 truncate text-[13px]"
                                            >{{ ws.name.toLowerCase() }}</span
                                        >
                                        <Check
                                            v-if="
                                                workspace &&
                                                ws.id === workspace.id
                                            "
                                            class="size-3.5 text-foreground"
                                        />
                                    </DropdownMenuItem>
                                    <DropdownMenuSeparator />
                                    <DropdownMenuLabel
                                        class="text-[11px] font-medium tracking-wide text-muted-foreground uppercase"
                                    >
                                        Cuenta
                                    </DropdownMenuLabel>
                                    <DropdownMenuItem as-child>
                                        <Link
                                            href="/onboarding"
                                            class="flex w-full cursor-pointer items-center"
                                        >
                                            Crear o unirse a un espacio de
                                            trabajo…
                                        </Link>
                                    </DropdownMenuItem>
                                    <DropdownMenuItem
                                        disabled
                                        class="cursor-pointer"
                                    >
                                        Añadir una cuenta…
                                    </DropdownMenuItem>
                                </DropdownMenuSubContent>
                            </DropdownMenuSub>
                            <DropdownMenuItem
                                class="flex cursor-pointer items-center justify-between"
                                @click="logout"
                            >
                                <span>Cerrar sesión</span>
                                <span
                                    class="font-mono text-[11px] text-muted-foreground"
                                    >Alt ⇧ Q</span
                                >
                            </DropdownMenuItem>
                        </DropdownMenuContent>
                    </DropdownMenu>

                    <div
                        class="ml-auto flex items-center gap-0.5 group-data-[collapsible=icon]:ml-0 group-data-[collapsible=icon]:flex-col"
                    >
                        <InvitationsBell />
                        <button
                            type="button"
                            class="rounded-md p-1.5 text-muted-foreground transition-colors hover:bg-sidebar-accent hover:text-foreground"
                            aria-label="Buscar"
                            title="Buscar (Ctrl+K)"
                            @click="openSearch"
                        >
                            <Search class="size-3.5" />
                        </button>
                        <button
                            type="button"
                            class="rounded-md p-1.5 text-muted-foreground transition-colors hover:bg-sidebar-accent hover:text-foreground"
                            aria-label="Nueva tarea"
                            title="Nueva tarea"
                            @click="newIssueOpen = true"
                        >
                            <PenSquare class="size-3.5" />
                        </button>
                    </div>
                </SidebarMenuItem>
            </SidebarMenu>
        </SidebarHeader>

        <SidebarContent>
            <SidebarGroup class="px-2 py-0">
                <SidebarMenu>
                    <SidebarMenuItem>
                        <SidebarMenuButton
                            as-child
                            :is-active="isInboxActive"
                            tooltip="Bandeja"
                        >
                            <Link :href="'/inbox'">
                                <Inbox />
                                <span>Bandeja</span>
                            </Link>
                        </SidebarMenuButton>
                    </SidebarMenuItem>
                    <SidebarMenuItem>
                        <SidebarMenuButton
                            as-child
                            :is-active="isMyIssuesActive"
                            tooltip="Mis tareas"
                        >
                            <Link :href="'/issues?assignee=me'">
                                <CheckCircle2 />
                                <span>Mis tareas</span>
                            </Link>
                        </SidebarMenuButton>
                    </SidebarMenuItem>
                </SidebarMenu>
            </SidebarGroup>

            <SidebarGroup class="px-2 py-0">
                <button
                    type="button"
                    class="flex w-full items-center gap-1 px-2 py-1.5 text-[11px] font-medium tracking-wide text-muted-foreground uppercase transition-colors group-data-[collapsible=icon]:hidden hover:text-foreground"
                    @click="workspaceOpen = !workspaceOpen"
                >
                    <ChevronRight
                        class="size-3 transition-transform"
                        :class="{ 'rotate-90': workspaceOpen }"
                    />
                    Espacio de trabajo
                </button>
                <SidebarMenu v-show="workspaceOpen">
                    <SidebarMenuItem>
                        <SidebarMenuButton
                            as-child
                            :is-active="isInitiativesActive"
                            tooltip="Objetivos"
                        >
                            <Link :href="'/initiatives'">
                                <Target />
                                <span>Objetivos</span>
                            </Link>
                        </SidebarMenuButton>
                    </SidebarMenuItem>
                    <SidebarMenuItem>
                        <SidebarMenuButton
                            as-child
                            :is-active="isProjectsActive"
                            tooltip="Proyectos"
                        >
                            <Link :href="'/projects'">
                                <FolderKanban />
                                <span>Proyectos</span>
                            </Link>
                        </SidebarMenuButton>
                    </SidebarMenuItem>
                    <SidebarMenuItem>
                        <SidebarMenuButton
                            as-child
                            :is-active="currentPath.startsWith('/clients')"
                            tooltip="Clientes"
                        >
                            <Link :href="'/clients'">
                                <Briefcase />
                                <span>Clientes</span>
                            </Link>
                        </SidebarMenuButton>
                    </SidebarMenuItem>
                    <SidebarMenuItem>
                        <SidebarMenuButton
                            as-child
                            :is-active="currentPath.startsWith('/offers')"
                            tooltip="Ofertas"
                        >
                            <Link :href="'/offers'">
                                <FileText />
                                <span>Ofertas</span>
                            </Link>
                        </SidebarMenuButton>
                    </SidebarMenuItem>
                    <SidebarMenuItem>
                        <SidebarMenuButton
                            as-child
                            :is-active="currentPath === '/decide'"
                            tooltip="Para decidir"
                        >
                            <Link :href="'/decide'">
                                <Scale />
                                <span>Para decidir</span>
                            </Link>
                        </SidebarMenuButton>
                    </SidebarMenuItem>
                    <SidebarMenuItem>
                        <SidebarMenuButton
                            as-child
                            :is-active="currentPath === '/plan'"
                            tooltip="Plan de desarrollo"
                        >
                            <Link :href="'/plan'">
                                <ListOrdered />
                                <span>Plan de desarrollo</span>
                            </Link>
                        </SidebarMenuButton>
                    </SidebarMenuItem>
                    <SidebarMenuItem>
                        <SidebarMenuButton
                            as-child
                            :is-active="currentPath === '/map'"
                            tooltip="Grafo global"
                        >
                            <Link :href="'/map'">
                                <Network />
                                <span>Grafo global</span>
                            </Link>
                        </SidebarMenuButton>
                    </SidebarMenuItem>
                    <SidebarMenuItem>
                        <SidebarMenuButton
                            as-child
                            :is-active="currentPath === '/changes'"
                            tooltip="Mapa de cambios"
                        >
                            <Link :href="'/changes'">
                                <Waypoints />
                                <span>Mapa de cambios</span>
                            </Link>
                        </SidebarMenuButton>
                    </SidebarMenuItem>
                    <SidebarMenuItem>
                        <SidebarMenuButton
                            as-child
                            :is-active="isViewsActive"
                            tooltip="Vistas"
                        >
                            <Link :href="'/views'">
                                <Layers />
                                <span>Vistas</span>
                            </Link>
                        </SidebarMenuButton>
                    </SidebarMenuItem>
                    <SidebarMenuItem>
                        <SidebarMenuButton
                            as-child
                            :is-active="currentPath === '/agents'"
                            tooltip="Equipo y agentes"
                        >
                            <Link :href="'/agents'">
                                <Bot />
                                <span>Equipo y agentes</span>
                            </Link>
                        </SidebarMenuButton>
                    </SidebarMenuItem>
                    <SidebarMenuItem>
                        <SidebarMenuButton
                            as-child
                            :is-active="currentPath === '/workspace/teams'"
                            tooltip="Equipos"
                        >
                            <Link :href="'/workspace/teams'">
                                <Users />
                                <span>Equipos</span>
                            </Link>
                        </SidebarMenuButton>
                    </SidebarMenuItem>
                    <SidebarMenuItem>
                        <SidebarMenuButton
                            as-child
                            :is-active="isTrashActive"
                            tooltip="Papelera"
                        >
                            <Link :href="'/trash'">
                                <Trash2 />
                                <span>Papelera</span>
                            </Link>
                        </SidebarMenuButton>
                    </SidebarMenuItem>
                </SidebarMenu>
            </SidebarGroup>

            <SidebarGroup v-if="favourites.length" class="px-2 py-0">
                <button
                    type="button"
                    class="flex w-full items-center gap-1 px-2 py-1.5 text-[11px] font-medium tracking-wide text-muted-foreground uppercase transition-colors hover:text-foreground"
                    @click="favouritesOpen = !favouritesOpen"
                >
                    <ChevronRight
                        class="size-3 transition-transform"
                        :class="{ 'rotate-90': favouritesOpen }"
                    />
                    Favoritos
                </button>
                <SidebarMenu v-show="favouritesOpen">
                    <SidebarMenuItem v-for="fav in favourites" :key="fav.id">
                        <SidebarMenuButton as-child :tooltip="fav.label">
                            <component
                                :is="
                                    favouriteLink(fav.href).element === 'link'
                                        ? Link
                                        : favouriteLink(fav.href).element
                                "
                                v-bind="favouriteLink(fav.href).attributes"
                            >
                                <span
                                    v-if="favouriteEmoji(fav)"
                                    class="text-[14px] leading-none"
                                    aria-hidden="true"
                                >
                                    {{ favouriteEmoji(fav) }}
                                </span>
                                <component
                                    v-else
                                    :is="favouriteIconComponent(fav)"
                                    :style="
                                        fav.color
                                            ? { color: fav.color }
                                            : undefined
                                    "
                                />
                                <span class="truncate">{{ fav.label }}</span>
                            </component>
                        </SidebarMenuButton>
                    </SidebarMenuItem>
                </SidebarMenu>
            </SidebarGroup>

            <SidebarGroup v-if="teams.length" class="px-2 py-0">
                <SidebarGroupLabel>Tus equipos</SidebarGroupLabel>
                <SidebarMenu>
                    <SidebarMenuItem
                        v-for="team in teams"
                        :key="team.id"
                        class="group/team"
                    >
                        <SidebarMenuButton
                            as-child
                            :tooltip="team.name"
                            class="pr-8"
                            :is-active="
                                isTeamIssuesActive(team.key) ||
                                isTeamProjectsActive(team.key) ||
                                isTeamCyclesActive(team.key) ||
                                isTeamMembersActive(team.key)
                            "
                        >
                            <Link :href="`/issues?team=${team.key}`">
                                <TeamIcon
                                    :icon="team.icon"
                                    :name="team.name"
                                    :color="team.color"
                                    :size="20"
                                />
                                <span class="truncate">{{ team.name }}</span>
                            </Link>
                        </SidebarMenuButton>
                        <DropdownMenu>
                            <DropdownMenuTrigger as-child>
                                <button
                                    type="button"
                                    class="absolute top-1.5 right-1.5 flex rounded p-0.5 text-muted-foreground opacity-0 transition-opacity group-hover/team:opacity-100 group-data-[collapsible=icon]:hidden hover:bg-sidebar-accent hover:text-foreground focus-visible:opacity-100 data-[state=open]:opacity-100 [@media(hover:none)]:opacity-100"
                                    aria-label="Menú del equipo"
                                    title="Menú del equipo"
                                >
                                    <MoreHorizontal class="size-3.5" />
                                </button>
                            </DropdownMenuTrigger>
                            <DropdownMenuContent
                                side="right"
                                align="start"
                                :side-offset="4"
                                class="w-48"
                            >
                                <DropdownMenuItem as-child>
                                    <Link
                                        :href="`/teams/${team.key}/settings`"
                                        class="flex w-full cursor-pointer items-center"
                                    >
                                        <Settings class="mr-2 size-3.5" />
                                        Ajustes del equipo
                                    </Link>
                                </DropdownMenuItem>
                                <DropdownMenuItem as-child>
                                    <Link
                                        :href="`/teams/${team.key}/members`"
                                        class="flex w-full cursor-pointer items-center"
                                    >
                                        <Users class="mr-2 size-3.5" />
                                        Miembros
                                    </Link>
                                </DropdownMenuItem>
                                <DropdownMenuItem as-child>
                                    <Link
                                        :href="`/teams/${team.key}/labels`"
                                        class="flex w-full cursor-pointer items-center"
                                    >
                                        <TagIcon class="mr-2 size-3.5" />
                                        Etiquetas
                                    </Link>
                                </DropdownMenuItem>
                            </DropdownMenuContent>
                        </DropdownMenu>
                        <SidebarMenuSub>
                            <SidebarMenuSubItem>
                                <SidebarMenuSubButton
                                    as-child
                                    :is-active="isTeamIssuesActive(team.key)"
                                >
                                    <Link :href="`/issues?team=${team.key}`">
                                        <LayoutGrid class="size-3.5" />
                                        <span>Tareas</span>
                                    </Link>
                                </SidebarMenuSubButton>
                            </SidebarMenuSubItem>
                            <SidebarMenuSubItem>
                                <SidebarMenuSubButton
                                    as-child
                                    :is-active="isTeamCyclesActive(team.key)"
                                >
                                    <Link :href="`/cycles?team=${team.key}`">
                                        <CalendarRange class="size-3.5" />
                                        <span>Sprints</span>
                                    </Link>
                                </SidebarMenuSubButton>
                                <SidebarMenuSub
                                    v-if="
                                        team.current_cycle_number ||
                                        team.upcoming_cycle_number
                                    "
                                >
                                    <SidebarMenuSubItem
                                        v-if="team.current_cycle_number"
                                    >
                                        <SidebarMenuSubButton as-child>
                                            <Link
                                                :href="`/cycles/${team.current_cycle_number}?team=${team.key}`"
                                            >
                                                <span>Actual</span>
                                            </Link>
                                        </SidebarMenuSubButton>
                                    </SidebarMenuSubItem>
                                    <SidebarMenuSubItem
                                        v-if="team.upcoming_cycle_number"
                                    >
                                        <SidebarMenuSubButton as-child>
                                            <Link
                                                :href="`/cycles/${team.upcoming_cycle_number}?team=${team.key}`"
                                            >
                                                <span>Próximo</span>
                                            </Link>
                                        </SidebarMenuSubButton>
                                    </SidebarMenuSubItem>
                                </SidebarMenuSub>
                            </SidebarMenuSubItem>
                            <SidebarMenuSubItem>
                                <SidebarMenuSubButton
                                    as-child
                                    :is-active="isTeamProjectsActive(team.key)"
                                >
                                    <Link :href="`/projects?team=${team.key}`">
                                        <FolderKanban class="size-3.5" />
                                        <span>Proyectos</span>
                                    </Link>
                                </SidebarMenuSubButton>
                            </SidebarMenuSubItem>
                            <SidebarMenuSubItem>
                                <SidebarMenuSubButton
                                    as-child
                                    :is-active="isTeamViewsActive(team.key)"
                                >
                                    <Link
                                        :href="`/views?scope=team&team=${team.key}`"
                                    >
                                        <Layers class="size-3.5" />
                                        <span>Vistas</span>
                                    </Link>
                                </SidebarMenuSubButton>
                            </SidebarMenuSubItem>
                            <SidebarMenuSubItem>
                                <SidebarMenuSubButton
                                    as-child
                                    :is-active="isTeamMembersActive(team.key)"
                                >
                                    <Link :href="`/teams/${team.key}/members`">
                                        <Users class="size-3.5" />
                                        <span>Miembros</span>
                                    </Link>
                                </SidebarMenuSubButton>
                            </SidebarMenuSubItem>
                        </SidebarMenuSub>
                    </SidebarMenuItem>
                </SidebarMenu>
            </SidebarGroup>
        </SidebarContent>

        <SidebarFooter>
            <!-- User menu — bottom of the sidebar -->
            <SidebarMenu v-if="currentUser">
                <SidebarMenuItem>
                    <DropdownMenu>
                        <DropdownMenuTrigger as-child>
                            <SidebarMenuButton
                                size="lg"
                                tooltip="Cuenta"
                                class="gap-2"
                            >
                                <Avatar
                                    :name="currentUser.name"
                                    :email="currentUser.email"
                                    :size="24"
                                />
                                <span
                                    class="grid flex-1 text-left leading-tight group-data-[collapsible=icon]:hidden"
                                >
                                    <span
                                        class="truncate text-[13px] font-medium"
                                        >{{ currentUser.name }}</span
                                    >
                                    <span
                                        class="truncate text-[11px] text-muted-foreground"
                                        >{{ currentUser.email }}</span
                                    >
                                </span>
                                <ChevronUp
                                    class="ml-auto size-3.5 text-muted-foreground group-data-[collapsible=icon]:hidden"
                                />
                            </SidebarMenuButton>
                        </DropdownMenuTrigger>
                        <DropdownMenuContent
                            side="top"
                            align="end"
                            class="w-60"
                        >
                            <div class="flex items-center gap-2 px-2 py-1.5">
                                <Avatar
                                    :name="currentUser.name"
                                    :email="currentUser.email"
                                    :size="28"
                                />
                                <div class="min-w-0">
                                    <div
                                        class="truncate text-[13px] font-medium"
                                    >
                                        {{ currentUser.name }}
                                    </div>
                                    <div
                                        class="truncate text-[11.5px] text-muted-foreground"
                                    >
                                        {{ currentUser.email }}
                                    </div>
                                </div>
                            </div>
                            <DropdownMenuSeparator />
                            <DropdownMenuItem as-child>
                                <Link :href="'/settings/profile'">
                                    <UserCircle class="size-3.5" />
                                    <span>Perfil</span>
                                </Link>
                            </DropdownMenuItem>
                            <DropdownMenuItem as-child>
                                <Link :href="'/settings/security'">
                                    <KeyRound class="size-3.5" />
                                    <span>Seguridad y contraseña</span>
                                </Link>
                            </DropdownMenuItem>
                            <DropdownMenuItem as-child>
                                <Link :href="'/settings/appearance'">
                                    <SunMoon class="size-3.5" />
                                    <span>Apariencia</span>
                                </Link>
                            </DropdownMenuItem>
                            <DropdownMenuSeparator />
                            <DropdownMenuItem as-child>
                                <Link :href="'/workspace/settings'">
                                    <Settings class="size-3.5" />
                                    <span>Ajustes del espacio de trabajo</span>
                                </Link>
                            </DropdownMenuItem>
                            <DropdownMenuItem as-child>
                                <Link :href="'/settings/github'">
                                    <Github class="size-3.5" />
                                    <span>Integración con GitHub</span>
                                </Link>
                            </DropdownMenuItem>
                            <DropdownMenuItem as-child>
                                <Link :href="'/settings/developer'">
                                    <Terminal class="size-3.5" />
                                    <span>Conectar asistentes (MCP)</span>
                                </Link>
                            </DropdownMenuItem>
                            <DropdownMenuSeparator />
                            <DropdownMenuItem
                                variant="destructive"
                                @select="signOut"
                            >
                                <LogOut class="size-3.5" />
                                <span>Cerrar sesión</span>
                            </DropdownMenuItem>
                        </DropdownMenuContent>
                    </DropdownMenu>
                </SidebarMenuItem>
            </SidebarMenu>
            <div
                class="px-2 pb-0.5 font-mono text-[10.5px] text-muted-foreground/70 group-data-[collapsible=icon]:hidden"
                :title="`Versión ${appVersion}${appVersionDate ? ' · ' + appVersionDate : ''}`"
                data-test="app-version"
            >
                AIMS {{ appVersion
                }}<span v-if="appVersionDate"> · {{ appVersionDate }}</span>
            </div>
        </SidebarFooter>

        <!-- Search dialog -->
        <Dialog v-model:open="searchOpen">
            <DialogContent class="overflow-hidden p-0 sm:max-w-xl">
                <DialogHeader class="sr-only">
                    <DialogTitle>Buscar</DialogTitle>
                    <DialogDescription>
                        Busca un equipo o ve a una página.
                    </DialogDescription>
                </DialogHeader>
                <div
                    class="flex items-center gap-2 border-b border-border px-3 py-2.5"
                >
                    <Search class="size-4 text-muted-foreground" />
                    <input
                        v-model="searchQuery"
                        autofocus
                        type="text"
                        placeholder="Buscar páginas, equipos…"
                        class="flex-1 bg-transparent text-[13.5px] outline-none placeholder:text-muted-foreground"
                        @keydown.enter.prevent="
                            searchResults[0] && gotoSearchItem(searchResults[0])
                        "
                    />
                    <kbd
                        class="rounded border border-border px-1.5 py-0.5 text-[10px] font-medium text-muted-foreground"
                    >
                        Esc
                    </kbd>
                </div>
                <ul
                    v-if="searchResults.length"
                    class="max-h-80 overflow-y-auto py-1"
                >
                    <li
                        v-for="(item, idx) in searchResults"
                        :key="`${item.kind}-${idx}-${item.label}`"
                    >
                        <button
                            type="button"
                            class="flex w-full items-center gap-2 px-3 py-2 text-left text-[13px] hover:bg-accent/60"
                            @click="gotoSearchItem(item)"
                        >
                            <span
                                v-if="item.kind === 'Team'"
                                class="flex size-4 shrink-0 items-center justify-center rounded text-[9px] font-semibold text-white uppercase"
                                :style="{
                                    backgroundColor: item.color || ENTITY_COLOR,
                                }"
                                >{{ item.label.charAt(0) }}</span
                            >
                            <Search
                                v-else
                                class="size-3.5 shrink-0 text-muted-foreground"
                            />
                            <span class="flex-1 truncate">{{
                                item.label
                            }}</span>
                            <span
                                class="text-[11px] tracking-wide text-muted-foreground uppercase"
                                >{{ KIND_LABEL[item.kind] ?? item.kind }}</span
                            >
                        </button>
                    </li>
                </ul>
                <div
                    v-else
                    class="px-4 py-6 text-center text-[12.5px] text-muted-foreground"
                >
                    Sin resultados.
                </div>

                <!-- Workspace search group (only when user has typed a query) -->
                <template v-if="searchQuery.trim()">
                    <div
                        class="border-t border-border px-3 pt-2.5 pb-1 text-[11px] font-medium tracking-wide text-muted-foreground uppercase"
                    >
                        Espacios de trabajo
                    </div>
                    <div class="px-3 pb-3">
                        <WorkspaceJoinSearch @joined="searchOpen = false" />
                    </div>
                </template>
            </DialogContent>
        </Dialog>

        <!-- New issue dialog -->
        <Dialog v-model:open="newIssueOpen">
            <DialogContent class="sm:max-w-lg">
                <DialogHeader>
                    <DialogTitle>Nueva tarea</DialogTitle>
                    <DialogDescription>
                        Crea una tarea rápidamente. Podrás completarla desde su
                        página.
                    </DialogDescription>
                </DialogHeader>
                <form class="space-y-4" @submit.prevent="submitNewIssue">
                    <div class="grid gap-2">
                        <Label for="ni-title">Título</Label>
                        <Input
                            id="ni-title"
                            v-model="newIssueTitle"
                            placeholder="¿Qué hay que hacer?"
                            autofocus
                            required
                        />
                    </div>
                    <div class="grid gap-2">
                        <Label for="ni-team">Equipo</Label>
                        <select
                            id="ni-team"
                            v-model="newIssueTeam"
                            required
                            class="h-9 w-full rounded-md border border-input bg-transparent px-3 text-[13px] outline-none focus-visible:border-ring"
                        >
                            <option
                                v-for="t in teams"
                                :key="t.id"
                                :value="t.key"
                            >
                                {{ t.name }} ({{ t.key }})
                            </option>
                        </select>
                    </div>
                    <p
                        v-if="newIssueError"
                        class="text-[12.5px] text-destructive"
                    >
                        {{ newIssueError }}
                    </p>
                    <DialogFooter>
                        <Button
                            type="button"
                            variant="ghost"
                            @click="newIssueOpen = false"
                        >
                            Cancelar
                        </Button>
                        <Button type="submit" :disabled="newIssueSubmitting">
                            <Plus class="mr-1 size-3.5" />
                            Crear tarea
                        </Button>
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>
    </Sidebar>
    <slot />
</template>
