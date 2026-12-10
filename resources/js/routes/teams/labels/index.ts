import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../wayfinder'
/**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::index
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:24
 * @route '/teams/{key}/labels'
 */
export const index = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(args, options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/teams/{key}/labels',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::index
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:24
 * @route '/teams/{key}/labels'
 */
index.url = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { key: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    key: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        key: args.key,
                }

    return index.definition.url
            .replace('{key}', parsedArgs.key.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::index
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:24
 * @route '/teams/{key}/labels'
 */
index.get = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(args, options),
    method: 'get',
})
/**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::index
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:24
 * @route '/teams/{key}/labels'
 */
index.head = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(args, options),
    method: 'head',
})

    /**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::index
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:24
 * @route '/teams/{key}/labels'
 */
    const indexForm = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: index.url(args, options),
        method: 'get',
    })

            /**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::index
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:24
 * @route '/teams/{key}/labels'
 */
        indexForm.get = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: index.url(args, options),
            method: 'get',
        })
            /**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::index
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:24
 * @route '/teams/{key}/labels'
 */
        indexForm.head = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: index.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    index.form = indexForm
/**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::store
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:51
 * @route '/teams/{key}/labels'
 */
export const store = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(args, options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/teams/{key}/labels',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::store
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:51
 * @route '/teams/{key}/labels'
 */
store.url = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { key: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    key: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        key: args.key,
                }

    return store.definition.url
            .replace('{key}', parsedArgs.key.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::store
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:51
 * @route '/teams/{key}/labels'
 */
store.post = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(args, options),
    method: 'post',
})

    /**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::store
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:51
 * @route '/teams/{key}/labels'
 */
    const storeForm = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: store.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::store
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:51
 * @route '/teams/{key}/labels'
 */
        storeForm.post = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: store.url(args, options),
            method: 'post',
        })
    
    store.form = storeForm
const labels = {
    index: Object.assign(index, index),
store: Object.assign(store, store),
}

export default labels