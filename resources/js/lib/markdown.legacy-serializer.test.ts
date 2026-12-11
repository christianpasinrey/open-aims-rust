// @vitest-environment jsdom
//
// The module edits DOMPurify's output as a string twice (the table wrapper and the issue-ref
// placeholders), and each edit is followed by another sanitize. Those second passes only matter
// in engines whose HTML serializer leaves `<` and `>` raw inside attribute values (the rule before
// the 2025 spec change; current Chromium, Firefox and jsdom escape them). Here every DOMPurify
// result is re-serialized that old way, so removing either second pass turns these tests red.
import type * as DOMPurifyModule from 'dompurify';
import { describe, expect, it, vi } from 'vitest';
import { renderMarkdown } from '@/lib/markdown';
import { assertInert, mountHtml, mountSegments } from '@/lib/markdown.testkit';

vi.mock('dompurify', async (importOriginal) => {
    const actual = await importOriginal<typeof DOMPurifyModule>();
    const VOID = new Set([
        'area',
        'base',
        'br',
        'col',
        'embed',
        'hr',
        'img',
        'input',
        'link',
        'meta',
        'source',
        'track',
        'wbr',
    ]);

    const escapeText = (s: string) =>
        s
            .replace(/&/g, '&amp;')
            .replace(/\xA0/g, '&nbsp;')
            .replace(/</g, '&lt;')
            .replace(/>/g, '&gt;');
    // The old attribute rule: only `&`, no-break space and `"` are escaped; `<` and `>` stay raw.
    const escapeAttr = (s: string) =>
        s
            .replace(/&/g, '&amp;')
            .replace(/\xA0/g, '&nbsp;')
            .replace(/"/g, '&quot;');

    const serialize = (node: Node): string => {
        if (node.nodeType === Node.TEXT_NODE) {
            return escapeText(node.textContent ?? '');
        }

        if (node.nodeType !== Node.ELEMENT_NODE) {
            return '';
        }

        const el = node as Element;
        const tag = el.localName;
        const attrs = Array.from(el.attributes)
            .map((a) => ` ${a.name}="${escapeAttr(a.value)}"`)
            .join('');

        if (VOID.has(tag)) {
            return `<${tag}${attrs}>`;
        }

        const children = Array.from(el.childNodes).map(serialize).join('');

        return `<${tag}${attrs}>${children}</${tag}>`;
    };

    const legacySerialize = (html: string): string => {
        const template = document.createElement('template');
        template.innerHTML = html;

        return Array.from(template.content.childNodes).map(serialize).join('');
    };

    const factory = (root?: Window) => {
        const instance = actual.default(root as never);
        const sanitize = instance.sanitize.bind(instance);
        instance.sanitize = ((dirty: string, cfg: object) =>
            legacySerialize(
                String(sanitize(dirty, cfg)),
            )) as typeof instance.sanitize;

        return instance;
    };

    return { ...actual, default: factory };
});

describe('with a serializer that leaves < and > raw in attribute values', () => {
    it('really serializes that way (guards the mock)', () => {
        expect(
            renderMarkdown('<a title="a>b" href="https://ok.example">x</a>'),
        ).toContain('title="a>b"');
    });

    // Needs the per-segment sanitize: the tag split ends `<a title="x>` at the first `>`, a
    // placeholder lands inside the attribute, and the next segment starts with a live <img>.
    it('an issue reference inside an attribute cannot smuggle an <img onerror>', () => {
        assertInert(
            mountSegments(
                '<a title="x>ENG-1<img src=x onerror=alert(1)>" href="https://ok.example">x</a>',
            ),
        );
    });

    // Needs the sanitize after the table wrapper: TABLE_RE matches inside the attribute and the
    // inserted `class="` closes `title`, so the <img> inside becomes an element.
    it('a <table> inside an attribute cannot break out through the table wrapper', () => {
        const source =
            '<a title="<table><img src=x onerror=alert(1)></table>" href="https://ok.example">x</a>';
        assertInert(mountHtml(source));
        assertInert(mountSegments(source));
    });
});
