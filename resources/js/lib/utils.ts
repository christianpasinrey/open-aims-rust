import type { InertiaLinkProps } from '@inertiajs/vue3';
import { clsx } from 'clsx';
import type { ClassValue } from 'clsx';
import { twMerge } from 'tailwind-merge';

export function cn(...inputs: ClassValue[]) {
    return twMerge(clsx(inputs));
}

export function toUrl(href: NonNullable<InertiaLinkProps['href']>) {
    return typeof href === 'string' ? href : href?.url;
}

const rtf = new Intl.RelativeTimeFormat('es', { numeric: 'auto' });

/**
 * "hace 5 minutos", "ayer", "hace 3 meses"… in Spanish. Empty string for a
 * missing date.
 */
export function relativeTime(iso: string | null | undefined): string {
    if (!iso) {
        return '';
    }

    const diff = Math.max(0, Date.now() - new Date(iso).getTime());
    const m = Math.floor(diff / 60000);

    if (m < 1) {
        return 'ahora mismo';
    }

    if (m < 60) {
        return rtf.format(-m, 'minute');
    }

    const h = Math.floor(m / 60);

    if (h < 24) {
        return rtf.format(-h, 'hour');
    }

    const days = Math.floor(h / 24);

    if (days < 30) {
        return rtf.format(-days, 'day');
    }

    const months = Math.floor(days / 30);

    if (months < 12) {
        return rtf.format(-months, 'month');
    }

    return rtf.format(-Math.floor(months / 12), 'year');
}

/** "15 de enero de 2027" from YYYY-MM-DD, with no time-zone shift. */
export function longDate(date: string): string {
    const [y, m, d] = date.slice(0, 10).split('-').map(Number);

    return new Date(y!, (m ?? 1) - 1, d ?? 1).toLocaleDateString('es-ES', {
        day: 'numeric',
        month: 'long',
        year: 'numeric',
    });
}
