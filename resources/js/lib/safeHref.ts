/**
 * A stored absolute URL for `:href`, or undefined when it is not http(s). Vue binds `:href` as is,
 * and link resources stored by the PHP app passed Laravel's `url` rule, which accepts about 250
 * `scheme://host` forms (`smb://`, `file://`, `ms-settings://`...). Callers render plain text
 * when this returns undefined. The scheme is read with the URL parser, as the browser reads it.
 */
export function safeHref(url: string | null | undefined): string | undefined {
    if (!url) {
        return undefined;
    }

    let parsed: URL;

    try {
        parsed = new URL(url);
    } catch {
        return undefined;
    }

    return parsed.protocol === 'http:' || parsed.protocol === 'https:'
        ? url
        : undefined;
}
