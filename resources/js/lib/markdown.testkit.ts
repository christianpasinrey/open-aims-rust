// Shared by the markdown test files. Not a test file itself; imported only from tests.
import { expect } from 'vitest';
import { renderMarkdown, renderMarkdownSegments } from '@/lib/markdown';

/** What MarkdownContent builds: each html segment assigned to its own span with v-html. */
export function mountSegments(source: string): HTMLElement {
    const root = document.createElement('div');

    for (const seg of renderMarkdownSegments(source)) {
        if (seg.kind === 'html') {
            const span = document.createElement('span');
            span.innerHTML = seg.html;
            root.appendChild(span);
        } else {
            const ref = document.createElement('issue-ref');
            ref.setAttribute('data-identifier', seg.identifier);
            ref.textContent = seg.identifier;
            root.appendChild(ref);
        }
    }

    return root;
}

/** What initiatives/Show.vue builds: the whole output in one v-html. */
export function mountHtml(source: string): HTMLElement {
    const root = document.createElement('div');
    root.innerHTML = renderMarkdown(source);

    return root;
}

const FORBIDDEN_TAGS = [
    'script',
    'iframe',
    'object',
    'embed',
    'form',
    'base',
    'meta',
    'link',
    'style',
    'frame',
    'frameset',
    'applet',
    'svg',
    'math',
    'textarea',
    'select',
    'button',
    'template',
    'noscript',
    'xmp',
    'noembed',
    'noframes',
    'plaintext',
    'mglyph',
    'use',
];
const URL_ATTRS = [
    'href',
    'src',
    'action',
    'formaction',
    'xlink:href',
    'srcset',
    'poster',
    'background',
    'data',
];
const ANY_SCHEME = /^[a-z][a-z0-9+.-]*:/i;
const ALLOWED_SCHEME = /^(?:https?|mailto):/i;

/**
 * Every vector the sanitizer must remove, collected so a failure lists all of them: forbidden
 * elements, event handlers, `style`, `id`/`name` (DOM clobbering), any URL scheme other than
 * http/https/mailto, and protocol-relative URLs. Written independently of the module's regex.
 */
export function vectors(root: HTMLElement): string[] {
    const found: string[] = [];

    for (const el of Array.from(root.querySelectorAll('*'))) {
        const tag = el.localName.toLowerCase();

        if (FORBIDDEN_TAGS.includes(tag)) {
            found.push(`<${tag}>`);
        }

        for (const attr of Array.from(el.attributes)) {
            const name = attr.name.toLowerCase();

            if (name.startsWith('on')) {
                found.push(`${tag}[${name}]`);
            }

            if (name === 'style' || name === 'id' || name === 'name') {
                found.push(`${tag}[${name}]`);
            }

            if (URL_ATTRS.includes(name) || name.endsWith(':href')) {
                // Browsers strip ASCII whitespace and control characters before reading the scheme.
                const normalized = attr.value.replace(
                    /[\x00-\x20\x7F-\xA0]/g,
                    '',
                );

                if (
                    ANY_SCHEME.test(normalized) &&
                    !ALLOWED_SCHEME.test(normalized)
                ) {
                    found.push(`${tag}[${name}=${attr.value}]`);
                }

                if (/^[/\\]{2}/.test(normalized)) {
                    found.push(`${tag}[${name}] protocol-relative`);
                }
            }
        }
    }

    return found;
}

/** A second parse of the serialized result catches markup that only turns hostile on re-parse. */
export function assertInert(root: HTMLElement): void {
    expect(vectors(root)).toEqual([]);
    const reparsed = document.createElement('div');
    reparsed.innerHTML = root.innerHTML;
    expect(vectors(reparsed)).toEqual([]);
}
