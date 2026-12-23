/** A link left on an issue: where to try it, a design, a document. */
export type WorkLink = {
    id: number;
    kind: 'probar' | 'diseno' | 'documento' | null;
    name: string;
    url: string;
};
