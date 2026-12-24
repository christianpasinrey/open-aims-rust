export type Progress = { total: number; completed: number; percent: number };

export type TaskSummary = {
    identifier?: string;
    title: string;
    state: { name: string; type: string; color: string } | null;
};

export type Group = {
    identifier?: string;
    title: string;
    summary: string | null;
    status: string;
    progress: Progress;
    delivery?: { date: string; done: boolean } | null;
};

export type Story = Group & {
    tasks: TaskSummary[];
    /** Offers: the épica it belongs to. */
    area?: string | null;
    /** Offers: how many tasks the story has when only some are included. */
    partial_of?: number | null;
};
