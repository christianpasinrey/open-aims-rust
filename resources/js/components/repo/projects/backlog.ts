export type BacklogIssue = {
    id: number;
    identifier: string;
    title: string;
    priority: number;
    estimate: number | null;
    state: { name: string; type: string; color: string } | null;
    assignee: string | null;
    cycle: { id: number; name: string } | null;
    team_id: number;
    due_date: string | null;
};

export type BacklogSprint = { id: number; team_id: number; name: string };
