export type EvidenceMedia = {
    id: number;
    kind: 'image' | 'video';
    name: string;
    url: string;
    size: number;
};

export type DeliveryEvidence = {
    criterion_id: number;
    criterion: string;
    met: boolean;
    note: string;
};

export type Delivery = {
    id: number;
    status: 'submitted' | 'approved' | 'returned' | 'superseded';
    summary: string;
    preview_url: string | null;
    submitted_by: { id: number; name: string; is_agent: boolean } | null;
    submitted_at: string | null;
    evidence: DeliveryEvidence[];
    decided_by: string | null;
    decided_at: string | null;
    feedback: string | null;
    shared_with_client: boolean;
    client_verdict: 'approved' | 'changes' | null;
    client_note: string | null;
    media: EvidenceMedia[];
};

/** A link left on an issue: where to try it, a design, a document. */
export type WorkLink = {
    id: number;
    kind: 'probar' | 'diseno' | 'documento' | null;
    name: string;
    url: string;
};
