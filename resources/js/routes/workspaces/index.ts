import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../wayfinder'
/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::store
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:28
 * @route '/workspaces'
 */
export const store = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/workspaces',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::store
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:28
 * @route '/workspaces'
 */
store.url = (options?: RouteQueryOptions) => {
    return store.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::store
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:28
 * @route '/workspaces'
 */
store.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

    /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::store
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:28
 * @route '/workspaces'
 */
    const storeForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: store.url(options),
        method: 'post',
    })

            /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::store
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:28
 * @route '/workspaces'
 */
        storeForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: store.url(options),
            method: 'post',
        })
    
    store.form = storeForm
/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceDiscoveryController::search
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceDiscoveryController.php:77
 * @route '/workspaces/search'
 */
export const search = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: search.url(options),
    method: 'get',
})

search.definition = {
    methods: ["get","head"],
    url: '/workspaces/search',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceDiscoveryController::search
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceDiscoveryController.php:77
 * @route '/workspaces/search'
 */
search.url = (options?: RouteQueryOptions) => {
    return search.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceDiscoveryController::search
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceDiscoveryController.php:77
 * @route '/workspaces/search'
 */
search.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: search.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceDiscoveryController::search
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceDiscoveryController.php:77
 * @route '/workspaces/search'
 */
search.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: search.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceDiscoveryController::search
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceDiscoveryController.php:77
 * @route '/workspaces/search'
 */
    const searchForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: search.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceDiscoveryController::search
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceDiscoveryController.php:77
 * @route '/workspaces/search'
 */
        searchForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: search.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceDiscoveryController::search
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceDiscoveryController.php:77
 * @route '/workspaces/search'
 */
        searchForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: search.url({
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    search.form = searchForm
/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceDiscoveryController::join
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceDiscoveryController.php:21
 * @route '/workspaces/{slug}/join'
 */
export const join = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: join.url(args, options),
    method: 'post',
})

join.definition = {
    methods: ["post"],
    url: '/workspaces/{slug}/join',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceDiscoveryController::join
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceDiscoveryController.php:21
 * @route '/workspaces/{slug}/join'
 */
join.url = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { slug: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    slug: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        slug: args.slug,
                }

    return join.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceDiscoveryController::join
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceDiscoveryController.php:21
 * @route '/workspaces/{slug}/join'
 */
join.post = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: join.url(args, options),
    method: 'post',
})

    /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceDiscoveryController::join
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceDiscoveryController.php:21
 * @route '/workspaces/{slug}/join'
 */
    const joinForm = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: join.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceDiscoveryController::join
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceDiscoveryController.php:21
 * @route '/workspaces/{slug}/join'
 */
        joinForm.post = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: join.url(args, options),
            method: 'post',
        })
    
    join.form = joinForm
const workspaces = {
    store: Object.assign(store, store),
search: Object.assign(search, search),
join: Object.assign(join, join),
}

export default workspaces