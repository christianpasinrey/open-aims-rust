import DOMPurify from 'dompurify';
import type { Config } from 'dompurify';
import { marked } from 'marked';

marked.setOptions({
    gfm: true,
    breaks: true,
});

/**
 * Markdown here is written by any workspace member (or an agent holding a member's token) and
 * shown to every other member through `v-html`, so every exported renderer returns HTML that has
 * been through DOMPurify with this allow-list. The unsanitized steps stay private to the module.
 */
const ALLOWED_TAGS = [
    'h1',
    'h2',
    'h3',
    'h4',
    'h5',
    'h6',
    'p',
    'br',
    'hr',
    'blockquote',
    'div',
    'span',
    'ul',
    'ol',
    'li',
    'input',
    'pre',
    'code',
    'kbd',
    'sup',
    'sub',
    'em',
    'strong',
    'b',
    'i',
    'del',
    's',
    'a',
    'img',
    'table',
    'thead',
    'tbody',
    'tfoot',
    'tr',
    'th',
    'td',
    'details',
    'summary',
];

// `class` is kept only for the table wrapper this module adds (see the attribute hook); `align`
// is how marked marks table column alignment; `type`/`checked` are task-list checkboxes; `start`
// is an ordered list's first number.
const ALLOWED_ATTR = [
    'href',
    'src',
    'alt',
    'title',
    'align',
    'type',
    'checked',
    'start',
    'open',
    'class',
];

/**
 * http, https, mailto, or a relative URL. A colon is only allowed after one of those schemes, so
 * javascript:, data:, vbscript: and every other scheme fail; `//host` and `/\host` (which browsers
 * read as protocol-relative) fail too. DOMPurify strips whitespace and control characters from the
 * value before testing it, which defeats `java\tscript:`.
 */
const SAFE_URL_RE =
    /^(?:(?:https?|mailto):|[^a-z/\\:]|\/(?![/\\])|[a-z0-9+.-]+(?:[^a-z0-9+.\-:]|$))/i;
// DOMPurify's own ATTR_WHITESPACE set: what it strips before it tests ALLOWED_URI_REGEXP.
const URL_WHITESPACE_RE =
    /[\x00-\x20\xA0\u1680\u180E\u2000-\u2029\u205F\u3000]/g;

const TABLE_WRAPPER_CLASS = 'overflow-x-auto';

const PURIFY_CONFIG: Config = {
    ALLOWED_TAGS,
    ALLOWED_ATTR,
    ALLOWED_URI_REGEXP: SAFE_URL_RE,
    ALLOW_DATA_ATTR: false,
    ALLOW_ARIA_ATTR: false,
    ALLOW_UNKNOWN_PROTOCOLS: false,
};

let purifier: ReturnType<typeof DOMPurify> | null = null;

function getPurifier(): ReturnType<typeof DOMPurify> | null {
    if (purifier) {
        return purifier;
    }

    if (typeof window === 'undefined') {
        return null;
    }

    // An instance of our own, so these hooks never leak into other DOMPurify users (mermaid,
    // force-graph's tooltips).
    const instance = DOMPurify(window);

    if (!instance.isSupported) {
        return null;
    }

    instance.addHook('uponSanitizeElement', (node, data) => {
        if (
            data.tagName === 'input' &&
            (node as Element).getAttribute?.('type')?.toLowerCase() !==
                'checkbox'
        ) {
            node.parentNode?.removeChild(node);
        }
    });

    instance.addHook('uponSanitizeAttribute', (node, data) => {
        if (data.attrName === 'class') {
            data.keepAttr =
                node.nodeName === 'DIV' &&
                data.attrValue === TABLE_WRAPPER_CLASS;
        }

        // DOMPurify lets `data:` through on <img src> whatever ALLOWED_URI_REGEXP says; this
        // applies the regex to every URL attribute without exception.
        if (
            (data.attrName === 'href' || data.attrName === 'src') &&
            !SAFE_URL_RE.test(data.attrValue.replace(URL_WHITESPACE_RE, ''))
        ) {
            data.keepAttr = false;
        }
    });

    instance.addHook('afterSanitizeAttributes', (node) => {
        if (node.nodeName === 'A' && node.hasAttribute('href')) {
            node.setAttribute('rel', 'noopener noreferrer');
        }
    });

    purifier = instance;

    return purifier;
}

/**
 * The only way HTML leaves this module. Without a DOM (no window: SSR or a worker) it fails
 * closed and returns nothing rather than returning markup it could not check.
 */
function sanitize(html: string): string {
    const instance = getPurifier();

    if (!instance) {
        return '';
    }

    return instance.sanitize(html, PURIFY_CONFIG) as string;
}

const TABLE_RE = /<table\b[\s\S]*?<\/table>/gi;

const ISSUE_REF_RE = /\b([A-Z][A-Z0-9]*-\d+)\b/g;
const ISSUE_REF_PLACEHOLDER_RE = /<<ISSUE-REF:([A-Z][A-Z0-9]*-\d+)>>/g;
const TAG_SPLIT_RE = /(<[^>]+>)/;
const CODE_OPEN_RE = /^<(code|pre)\b/i;
const CODE_CLOSE_RE = /^<\/(code|pre)>/i;

/**
 * Wrap LAM-XXX style identifiers in inline placeholders that renderMarkdownSegments() turns into
 * ref segments. Skips `<code>` / `<pre>` regions so identifiers inside code blocks render as
 * plain text. It works on the HTML string, so a placeholder can land inside an attribute value;
 * that is why every segment cut at a placeholder is sanitized again on its own.
 */
function wrapIssueRefs(html: string): string {
    const parts = html.split(TAG_SPLIT_RE);
    let inCode = 0;
    let i = 0;

    return parts
        .map((part) => {
            const isTag = i++ % 2 === 1;

            if (isTag) {
                if (CODE_OPEN_RE.test(part)) {
                    inCode++;
                }

                if (CODE_CLOSE_RE.test(part)) {
                    inCode = Math.max(0, inCode - 1);
                }

                return part;
            }

            if (inCode > 0) {
                return part;
            }

            return part.replace(ISSUE_REF_RE, '<<ISSUE-REF:$1>>');
        })
        .join('');
}

/**
 * repo stores inline issue references in descriptions as
 *   <issue id="UUID">LAM-128</issue>
 * Strip the wrapper before markdown parsing so the inner identifier is left
 * as a plain LAM-XXX token that wrapIssueRefs() then tags as a hover-card ref.
 */
const REPO_ISSUE_TAG_RE = /<issue\b[^>]*>([A-Z][A-Z0-9]*-\d+)<\/issue>/g;

/**
 * Defensive scrub for the repo-MCP truncation marker that may appear in
 * imported descriptions. We never want to surface it in the UI.
 */
const TRUNCATION_MARKER_RE =
    /\s*\(truncated,\s*use\s*`?get_(?:issue|project)`?\s*for\s*full\s*description\)\s*/gi;

/**
 * Markdown to sanitized HTML. marked's task-list checkboxes come out `disabled`; the sanitizer
 * drops that attribute so MarkdownContent can wire click handlers to them.
 */
function renderSanitized(source: string): string {
    const preprocessed = source
        .replace(TRUNCATION_MARKER_RE, '')
        .replace(REPO_ISSUE_TAG_RE, '$1');
    const html = sanitize(
        marked.parse(preprocessed, { async: false }) as string,
    );

    // Sanitized again: the wrapper is a string edit, and a `<table>` inside an attribute value
    // would otherwise let the inserted quote close that attribute.
    return sanitize(
        html.replace(
            TABLE_RE,
            (match) => `<div class="${TABLE_WRAPPER_CLASS}">${match}</div>`,
        ),
    );
}

/** Rendered, sanitized HTML for a `v-html` sink. Issue identifiers stay plain text. */
export function renderMarkdown(source: string | null | undefined): string {
    if (!source) {
        return '';
    }

    return renderSanitized(source);
}

export type MarkdownSegment =
    { kind: 'html'; html: string } | { kind: 'ref'; identifier: string };

/**
 * Rendered markdown cut at each issue identifier, for MarkdownContent: `html` segments go to
 * `v-html`, `ref` segments become hover cards. Each `html` segment is parsed by the browser on its
 * own, so each one is sanitized on its own.
 */
export function renderMarkdownSegments(
    source: string | null | undefined,
): MarkdownSegment[] {
    if (!source) {
        return [];
    }

    const html = wrapIssueRefs(renderSanitized(source));
    const out: MarkdownSegment[] = [];
    let lastIndex = 0;

    for (const match of html.matchAll(ISSUE_REF_PLACEHOLDER_RE)) {
        if (match.index > lastIndex) {
            out.push({
                kind: 'html',
                html: sanitize(html.slice(lastIndex, match.index)),
            });
        }

        out.push({ kind: 'ref', identifier: match[1] });
        lastIndex = match.index + match[0].length;
    }

    if (lastIndex < html.length) {
        out.push({ kind: 'html', html: sanitize(html.slice(lastIndex)) });
    }

    return out;
}
