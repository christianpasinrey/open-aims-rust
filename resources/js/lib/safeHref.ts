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

/**
 * The `href` of a stored favourite for `:href`, or undefined when it is not safe. Favourites hold
 * whatever the member sent (the server stores any scheme, as the PHP app did), and the sidebar
 * binds them: an app path (`/issues/ENG-1`, a single leading slash) and an absolute http(s) URL
 * pass; `javascript:`, `data:`, `//host`, `/\host` and anything with a control character (a browser
 * drops tabs and newlines from a URL, so `/<TAB>/host` would read as `//host`) do not.
 */
export function safeFavouriteHref(
    href: string | null | undefined,
): string | undefined {
    if (!href) {
        return undefined;
    }

    // eslint-disable-next-line no-control-regex
    if (/^\/(?![/\\])[^\\\u0000-\u001f\u007f]*$/.test(href)) {
        return href;
    }

    return safeHref(href);
}
