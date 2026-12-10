import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../wayfinder'
/**
* @see \App\Http\Controllers\Settings\PersonalTokenController::index
 * @see app/Http/Controllers/Settings/PersonalTokenController.php:26
 * @route '/settings/developer/tokens'
 */
export const index = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/settings/developer/tokens',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Http\Controllers\Settings\PersonalTokenController::index
 * @see app/Http/Controllers/Settings/PersonalTokenController.php:26
 * @route '/settings/developer/tokens'
 */
index.url = (options?: RouteQueryOptions) => {
    return index.definition.url + queryParams(options)
}

/**
* @see \App\Http\Controllers\Settings\PersonalTokenController::index
 * @see app/Http/Controllers/Settings/PersonalTokenController.php:26
 * @route '/settings/developer/tokens'
 */
index.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})
/**
* @see \App\Http\Controllers\Settings\PersonalTokenController::index
 * @see app/Http/Controllers/Settings/PersonalTokenController.php:26
 * @route '/settings/developer/tokens'
 */
index.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(options),
    method: 'head',
})

    /**
* @see \App\Http\Controllers\Settings\PersonalTokenController::index
 * @see app/Http/Controllers/Settings/PersonalTokenController.php:26
 * @route '/settings/developer/tokens'
 */
    const indexForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: index.url(options),
        method: 'get',
    })

            /**
* @see \App\Http\Controllers\Settings\PersonalTokenController::index
 * @see app/Http/Controllers/Settings/PersonalTokenController.php:26
 * @route '/settings/developer/tokens'
 */
        indexForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: index.url(options),
            method: 'get',
        })
            /**
* @see \App\Http\Controllers\Settings\PersonalTokenController::index
 * @see app/Http/Controllers/Settings/PersonalTokenController.php:26
 * @route '/settings/developer/tokens'
 */
        indexForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: index.url({
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    index.form = indexForm
/**
* @see \App\Http\Controllers\Settings\PersonalTokenController::store
 * @see app/Http/Controllers/Settings/PersonalTokenController.php:37
 * @route '/settings/developer/tokens'
 */
export const store = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/settings/developer/tokens',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Http\Controllers\Settings\PersonalTokenController::store
 * @see app/Http/Controllers/Settings/PersonalTokenController.php:37
 * @route '/settings/developer/tokens'
 */
store.url = (options?: RouteQueryOptions) => {
    return store.definition.url + queryParams(options)
}

/**
* @see \App\Http\Controllers\Settings\PersonalTokenController::store
 * @see app/Http/Controllers/Settings/PersonalTokenController.php:37
 * @route '/settings/developer/tokens'
 */
store.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

    /**
* @see \App\Http\Controllers\Settings\PersonalTokenController::store
 * @see app/Http/Controllers/Settings/PersonalTokenController.php:37
 * @route '/settings/developer/tokens'
 */
    const storeForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: store.url(options),
        method: 'post',
    })

            /**
* @see \App\Http\Controllers\Settings\PersonalTokenController::store
 * @see app/Http/Controllers/Settings/PersonalTokenController.php:37
 * @route '/settings/developer/tokens'
 */
        storeForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: store.url(options),
            method: 'post',
        })
    
    store.form = storeForm
/**
* @see \App\Http\Controllers\Settings\PersonalTokenController::destroy
 * @see app/Http/Controllers/Settings/PersonalTokenController.php:55
 * @route '/settings/developer/tokens/{tokenId}'
 */
export const destroy = (args: { tokenId: string | number } | [tokenId: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

destroy.definition = {
    methods: ["delete"],
    url: '/settings/developer/tokens/{tokenId}',
} satisfies RouteDefinition<["delete"]>

/**
* @see \App\Http\Controllers\Settings\PersonalTokenController::destroy
 * @see app/Http/Controllers/Settings/PersonalTokenController.php:55
 * @route '/settings/developer/tokens/{tokenId}'
 */
destroy.url = (args: { tokenId: string | number } | [tokenId: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { tokenId: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    tokenId: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        tokenId: args.tokenId,
                }

    return destroy.definition.url
            .replace('{tokenId}', parsedArgs.tokenId.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Settings\PersonalTokenController::destroy
 * @see app/Http/Controllers/Settings/PersonalTokenController.php:55
 * @route '/settings/developer/tokens/{tokenId}'
 */
destroy.delete = (args: { tokenId: string | number } | [tokenId: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

    /**
* @see \App\Http\Controllers\Settings\PersonalTokenController::destroy
 * @see app/Http/Controllers/Settings/PersonalTokenController.php:55
 * @route '/settings/developer/tokens/{tokenId}'
 */
    const destroyForm = (args: { tokenId: string | number } | [tokenId: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: destroy.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'DELETE',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Http\Controllers\Settings\PersonalTokenController::destroy
 * @see app/Http/Controllers/Settings/PersonalTokenController.php:55
 * @route '/settings/developer/tokens/{tokenId}'
 */
        destroyForm.delete = (args: { tokenId: string | number } | [tokenId: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: destroy.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'DELETE',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    destroy.form = destroyForm
const tokens = {
    index: Object.assign(index, index),
store: Object.assign(store, store),
destroy: Object.assign(destroy, destroy),
}

export default tokens