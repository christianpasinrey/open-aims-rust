import { describe, expect, it } from 'vitest';
import {
    favouriteLink,
    favouriteTarget,
    safeFavouriteHref,
    safeHref,
} from '@/lib/safeHref';

describe('safeFavouriteHref', () => {
    it.each([
        '/inbox',
        '/issues/ENG-1',
        '/issues?assignee=me&team=ENG',
        '/views/12#top',
        '/',
        'https://example.com/doc',
        'http://example.com/a?b=c',
    ])('keeps %s', (href) => {
        expect(safeFavouriteHref(href)).toBe(href);
    });

    it.each([
        'javascript:alert(1)',
        'JaVaScRiPt:alert(1)',
        ' javascript:alert(1)',
        'data:text/html,<script>alert(1)</script>',
        'vbscript:msgbox(1)',
        '//evil.example/x',
        '/\\evil.example',
        '/\t/evil.example',
        '/\n/evil.example',
        '/\r/evil.example',
        '\\\\evil.example',
        'smb://attacker.example/share',
        'file://server/share',
        'mailto:a@example.com',
        'inbox',
        // The sidebar renders an unsafe favourite as plain text, never as a link to `#`.
        '#',
        '',
        null,
        undefined,
    ])('drops %s', (href) => {
        expect(safeFavouriteHref(href)).toBeUndefined();
    });
});

// Security review M1 (Phase 3 close-out): only an app path becomes an Inertia `Link`. An Inertia
// visit to another origin that answers plain HTML would be written into a same-origin frame, so an
// absolute http(s) favourite is an ordinary anchor that opens apart; anything else is text.
describe('favouriteTarget', () => {
    it.each(['/inbox', '/issues/ENG-1', '/issues?assignee=me&team=ENG', '/'])(
        'routes the app path %s through Inertia',
        (href) => {
            expect(favouriteTarget(href)).toEqual({ kind: 'app', href });
        },
    );

    it.each([
        'https://example.com/doc',
        'http://example.com/a?b=c',
        'HTTPS://EXAMPLE.COM/',
    ])('opens the external address %s as a plain anchor', (href) => {
        expect(favouriteTarget(href)).toEqual({
            kind: 'external',
            href,
            target: '_blank',
            rel: 'noopener noreferrer',
        });
    });

    it.each([
        'javascript:alert(1)',
        'data:text/html,<script>alert(1)</script>',
        '//evil.example/x',
        '/\\evil.example',
        '/\t/evil.example',
        'smb://attacker.example/share',
        'inbox',
        '#',
        '',
        null,
        undefined,
    ])('renders %s as text', (href) => {
        expect(favouriteTarget(href)).toEqual({ kind: 'text' });
    });
});

// What the sidebar template binds: `link` is the Inertia `Link`, the others are plain elements.
describe('favouriteLink', () => {
    it('binds an app path to the Inertia Link', () => {
        expect(favouriteLink('/issues/ENG-1')).toEqual({
            element: 'link',
            attributes: { href: '/issues/ENG-1' },
        });
    });

    it('binds an external address to a plain anchor opened apart', () => {
        expect(favouriteLink('https://example.com/doc')).toEqual({
            element: 'a',
            attributes: {
                href: 'https://example.com/doc',
                target: '_blank',
                rel: 'noopener noreferrer',
            },
        });
    });

    it.each(['javascript:alert(1)', '//evil.example/x', null])(
        'binds %s to a span with no href',
        (href) => {
            expect(favouriteLink(href)).toEqual({
                element: 'span',
                attributes: {},
            });
        },
    );
});

describe('safeHref', () => {
    it.each([
        'https://example.com/doc',
        'http://example.com/a?b=c#d',
        'HTTPS://EXAMPLE.COM/',
        'https://user@example.com/',
    ])('keeps %s', (url) => {
        expect(safeHref(url)).toBe(url);
    });

    it.each([
        'javascript:alert(1)',
        'JaVaScRiPt:alert(1)',
        ' javascript:alert(1)',
        'java\tscript:alert(1)',
        'javascript://example.com/%0Aalert(1)',
        'vbscript:msgbox(1)',
        'data:text/html,<script>alert(1)</script>',
        'data://example.com/x',
        'smb://attacker.example/share',
        'file://server/share',
        'ms-settings://display',
        'steam://run/1',
        'ftp://example.com/',
        'mailto:a@example.com',
        '//example.com/x',
        '/relative/path',
        'not a url',
        '',
        null,
        undefined,
    ])('drops %s', (url) => {
        expect(safeHref(url)).toBeUndefined();
    });
});
