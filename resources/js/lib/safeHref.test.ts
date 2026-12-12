import { describe, expect, it } from 'vitest';
import { safeFavouriteHref, safeHref } from '@/lib/safeHref';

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
