import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../wayfinder'
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectResourceController::store
 * @see app/Modules/Projects/Http/Controllers/ProjectResourceController.php:23
 * @route '/projects/{slug}/resources'
 */
export const store = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(args, options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/projects/{slug}/resources',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectResourceController::store
 * @see app/Modules/Projects/Http/Controllers/ProjectResourceController.php:23
 * @route '/projects/{slug}/resources'
 */
store.url = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return store.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectResourceController::store
 * @see app/Modules/Projects/Http/Controllers/ProjectResourceController.php:23
 * @route '/projects/{slug}/resources'
 */
store.post = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(args, options),
    method: 'post',
})

    /**
* @see \App\Modules\Projects\Http\Controllers\ProjectResourceController::store
 * @see app/Modules/Projects/Http/Controllers/ProjectResourceController.php:23
 * @route '/projects/{slug}/resources'
 */
    const storeForm = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: store.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectResourceController::store
 * @see app/Modules/Projects/Http/Controllers/ProjectResourceController.php:23
 * @route '/projects/{slug}/resources'
 */
        storeForm.post = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: store.url(args, options),
            method: 'post',
        })
    
    store.form = storeForm
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectResourceController::destroy
 * @see app/Modules/Projects/Http/Controllers/ProjectResourceController.php:101
 * @route '/projects/{slug}/resources/{id}'
 */
export const destroy = (args: { slug: string | number, id: string | number } | [slug: string | number, id: string | number ], options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

destroy.definition = {
    methods: ["delete"],
    url: '/projects/{slug}/resources/{id}',
} satisfies RouteDefinition<["delete"]>

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectResourceController::destroy
 * @see app/Modules/Projects/Http/Controllers/ProjectResourceController.php:101
 * @route '/projects/{slug}/resources/{id}'
 */
destroy.url = (args: { slug: string | number, id: string | number } | [slug: string | number, id: string | number ], options?: RouteQueryOptions) => {
    if (Array.isArray(args)) {
        args = {
                    slug: args[0],
                    id: args[1],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        slug: args.slug,
                                id: args.id,
                }

    return destroy.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace('{id}', parsedArgs.id.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectResourceController::destroy
 * @see app/Modules/Projects/Http/Controllers/ProjectResourceController.php:101
 * @route '/projects/{slug}/resources/{id}'
 */
destroy.delete = (args: { slug: string | number, id: string | number } | [slug: string | number, id: string | number ], options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

    /**
* @see \App\Modules\Projects\Http\Controllers\ProjectResourceController::destroy
 * @see app/Modules/Projects/Http/Controllers/ProjectResourceController.php:101
 * @route '/projects/{slug}/resources/{id}'
 */
    const destroyForm = (args: { slug: string | number, id: string | number } | [slug: string | number, id: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: destroy.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'DELETE',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectResourceController::destroy
 * @see app/Modules/Projects/Http/Controllers/ProjectResourceController.php:101
 * @route '/projects/{slug}/resources/{id}'
 */
        destroyForm.delete = (args: { slug: string | number, id: string | number } | [slug: string | number, id: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: destroy.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'DELETE',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    destroy.form = destroyForm
const resources = {
    store: Object.assign(store, store),
destroy: Object.assign(destroy, destroy),
}

export default resources