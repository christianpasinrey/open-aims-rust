import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../wayfinder'
/**
* @see \App\Modules\Issues\Http\Controllers\IssueResourceController::store
 * @see app/Modules/Issues/Http/Controllers/IssueResourceController.php:24
 * @route '/issues/{identifier}/resources'
 */
export const store = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(args, options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/issues/{identifier}/resources',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Issues\Http\Controllers\IssueResourceController::store
 * @see app/Modules/Issues/Http/Controllers/IssueResourceController.php:24
 * @route '/issues/{identifier}/resources'
 */
store.url = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { identifier: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    identifier: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        identifier: args.identifier,
                }

    return store.definition.url
            .replace('{identifier}', parsedArgs.identifier.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Issues\Http\Controllers\IssueResourceController::store
 * @see app/Modules/Issues/Http/Controllers/IssueResourceController.php:24
 * @route '/issues/{identifier}/resources'
 */
store.post = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(args, options),
    method: 'post',
})

    /**
* @see \App\Modules\Issues\Http\Controllers\IssueResourceController::store
 * @see app/Modules/Issues/Http/Controllers/IssueResourceController.php:24
 * @route '/issues/{identifier}/resources'
 */
    const storeForm = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: store.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Modules\Issues\Http\Controllers\IssueResourceController::store
 * @see app/Modules/Issues/Http/Controllers/IssueResourceController.php:24
 * @route '/issues/{identifier}/resources'
 */
        storeForm.post = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: store.url(args, options),
            method: 'post',
        })
    
    store.form = storeForm
/**
* @see \App\Modules\Issues\Http\Controllers\IssueResourceController::destroy
 * @see app/Modules/Issues/Http/Controllers/IssueResourceController.php:102
 * @route '/issues/{identifier}/resources/{id}'
 */
export const destroy = (args: { identifier: string | number, id: string | number } | [identifier: string | number, id: string | number ], options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

destroy.definition = {
    methods: ["delete"],
    url: '/issues/{identifier}/resources/{id}',
} satisfies RouteDefinition<["delete"]>

/**
* @see \App\Modules\Issues\Http\Controllers\IssueResourceController::destroy
 * @see app/Modules/Issues/Http/Controllers/IssueResourceController.php:102
 * @route '/issues/{identifier}/resources/{id}'
 */
destroy.url = (args: { identifier: string | number, id: string | number } | [identifier: string | number, id: string | number ], options?: RouteQueryOptions) => {
    if (Array.isArray(args)) {
        args = {
                    identifier: args[0],
                    id: args[1],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        identifier: args.identifier,
                                id: args.id,
                }

    return destroy.definition.url
            .replace('{identifier}', parsedArgs.identifier.toString())
            .replace('{id}', parsedArgs.id.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Issues\Http\Controllers\IssueResourceController::destroy
 * @see app/Modules/Issues/Http/Controllers/IssueResourceController.php:102
 * @route '/issues/{identifier}/resources/{id}'
 */
destroy.delete = (args: { identifier: string | number, id: string | number } | [identifier: string | number, id: string | number ], options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

    /**
* @see \App\Modules\Issues\Http\Controllers\IssueResourceController::destroy
 * @see app/Modules/Issues/Http/Controllers/IssueResourceController.php:102
 * @route '/issues/{identifier}/resources/{id}'
 */
    const destroyForm = (args: { identifier: string | number, id: string | number } | [identifier: string | number, id: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: destroy.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'DELETE',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Issues\Http\Controllers\IssueResourceController::destroy
 * @see app/Modules/Issues/Http/Controllers/IssueResourceController.php:102
 * @route '/issues/{identifier}/resources/{id}'
 */
        destroyForm.delete = (args: { identifier: string | number, id: string | number } | [identifier: string | number, id: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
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