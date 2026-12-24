const EUR = new Intl.NumberFormat('es-ES', {
    style: 'currency',
    currency: 'EUR',
});

/** 123456 → "1.234,56 €" */
export function formatEuros(cents: number): string {
    return EUR.format(cents / 100);
}

/** 123456 → "1234,56" (for editing in an input). */
export function centsToInput(cents: number): string {
    return (cents / 100).toFixed(2).replace('.', ',');
}

export function vatCents(cents: number, rate: number): number {
    return Math.round((cents * rate) / 100);
}

/** What a number input holds → what the server takes; empty is `null`. */
export function toNumber(value: string | number): number | null {
    return value === '' ? null : Number(value);
}

export const PACKAGE_STATUS: Record<string, { label: string; class: string }> =
    {
        pending: {
            label: 'Pendiente',
            class: 'bg-muted text-muted-foreground',
        },
        accepted: {
            label: 'Aceptado',
            class: 'bg-[#3f8f5f]/15 text-[#2f6f4a] dark:text-[#7fc79c]',
        },
        rejected: {
            label: 'Rechazado',
            class: 'bg-destructive/10 text-destructive',
        },
    };
