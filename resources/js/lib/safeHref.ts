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

/** How the sidebar renders a stored favourite (see {@link favouriteTarget}). */
export type FavouriteTarget =
    | { kind: 'app'; href: string }
    | {
          kind: 'external';
          href: string;
          target: '_blank';
          rel: 'noopener noreferrer';
      }
    | { kind: 'text' };

/**
 * A stored favourite as the sidebar renders it. Only an app path is an Inertia `Link`: an Inertia
 * visit to another origin that answers plain HTML is written into a frame of the app's own origin,
 * where its scripts would run with the user's session. An absolute http(s) address is a plain
 * anchor opened apart (`noopener noreferrer`); anything {@link safeFavouriteHref} drops is text.
 */
export function favouriteTarget(
    href: string | null | undefined,
): FavouriteTarget {
    const safe = safeFavouriteHref(href);

    if (!safe) {
        return { kind: 'text' };
    }

    if (safe.startsWith('/')) {
        return { kind: 'app', href: safe };
    }

    return {
        kind: 'external',
        href: safe,
        target: '_blank',
        rel: 'noopener noreferrer',
    };
}

/** The element and attributes of a favourite's link in the sidebar. */
export function favouriteLink(href: string | null | undefined): {
    element: 'link' | 'a' | 'span';
    attributes: Record<string, string>;
} {
    const target = favouriteTarget(href);

    switch (target.kind) {
        case 'app':
            return { element: 'link', attributes: { href: target.href } };
        case 'external':
            return {
                element: 'a',
                attributes: {
                    href: target.href,
                    target: target.target,
                    rel: target.rel,
                },
            };
        default:
            return { element: 'span', attributes: {} };
    }
}
