import { usePage } from '@inertiajs/vue3';
import type { ComputedRef } from 'vue';
import { computed } from 'vue';

type SharedProps = {
    workspace?: { id: number } | null;
    user_workspaces?: { id: number; role: string }[] | null;
};

/**
 * The current user's role in the active workspace, from the shared
 * `workspace` + `user_workspaces` props. Mirrors WorkspaceRole on the
 * server: admins are owners and admins; guests cannot edit.
 */
export function useWorkspaceRole(): {
    role: ComputedRef<string | null>;
    isAdmin: ComputedRef<boolean>;
} {
    const page = usePage();
    const role = computed<string | null>(() => {
        const props = page.props as SharedProps;
        const id = props.workspace?.id;

        return props.user_workspaces?.find((w) => w.id === id)?.role ?? null;
    });

    return {
        role,
        isAdmin: computed(
            () => role.value === 'owner' || role.value === 'admin',
        ),
    };
}
