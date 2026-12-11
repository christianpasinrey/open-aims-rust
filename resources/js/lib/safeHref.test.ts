import { describe, expect, it } from 'vitest';
import { safeHref } from '@/lib/safeHref';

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
