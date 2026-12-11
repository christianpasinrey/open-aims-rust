import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../wayfinder'
/**
* @see \App\Modules\Cycles\Http\Controllers\CycleResourceController::store
 * @see app/Modules/Cycles/Http/Controllers/CycleResourceController.php:18
 * @route '/cycles/{number}/resources'
 */
export const store = (args: { number: string | number } | [number: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(args, options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/cycles/{number}/resources',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Cycles\Http\Controllers\CycleResourceController::store
 * @see app/Modules/Cycles/Http/Controllers/CycleResourceController.php:18
 * @route '/cycles/{number}/resources'
 */
store.url = (args: { number: string | number } | [number: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { number: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    number: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        number: args.number,
                }

    return store.definition.url
            .replace('{number}', parsedArgs.number.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Cycles\Http\Controllers\CycleResourceController::store
 * @see app/Modules/Cycles/Http/Controllers/CycleResourceController.php:18
 * @route '/cycles/{number}/resources'
 */
store.post = (args: { number: string | number } | [number: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(args, options),
    method: 'post',
})

    /**
* @see \App\Modules\Cycles\Http\Controllers\CycleResourceController::store
 * @see app/Modules/Cycles/Http/Controllers/CycleResourceController.php:18
 * @route '/cycles/{number}/resources'
 */
    const storeForm = (args: { number: string | number } | [number: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: store.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Modules\Cycles\Http\Controllers\CycleResourceController::store
 * @see app/Modules/Cycles/Http/Controllers/CycleResourceController.php:18
 * @route '/cycles/{number}/resources'
 */
        storeForm.post = (args: { number: string | number } | [number: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: store.url(args, options),
            method: 'post',
        })
    
    store.form = storeForm
/**
* @see \App\Modules\Cycles\Http\Controllers\CycleResourceController::destroy
 * @see app/Modules/Cycles/Http/Controllers/CycleResourceController.php:69
 * @route '/cycles/{number}/resources/{id}'
 */
export const destroy = (args: { number: string | number, id: string | number } | [number: string | number, id: string | number ], options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

destroy.definition = {
    methods: ["delete"],
    url: '/cycles/{number}/resources/{id}',
} satisfies RouteDefinition<["delete"]>

/**
* @see \App\Modules\Cycles\Http\Controllers\CycleResourceController::destroy
 * @see app/Modules/Cycles/Http/Controllers/CycleResourceController.php:69
 * @route '/cycles/{number}/resources/{id}'
 */
destroy.url = (args: { number: string | number, id: string | number } | [number: string | number, id: string | number ], options?: RouteQueryOptions) => {
    if (Array.isArray(args)) {
        args = {
                    number: args[0],
                    id: args[1],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        number: args.number,
                                id: args.id,
                }

    return destroy.definition.url
            .replace('{number}', parsedArgs.number.toString())
            .replace('{id}', parsedArgs.id.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Cycles\Http\Controllers\CycleResourceController::destroy
 * @see app/Modules/Cycles/Http/Controllers/CycleResourceController.php:69
 * @route '/cycles/{number}/resources/{id}'
 */
destroy.delete = (args: { number: string | number, id: string | number } | [number: string | number, id: string | number ], options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

    /**
* @see \App\Modules\Cycles\Http\Controllers\CycleResourceController::destroy
 * @see app/Modules/Cycles/Http/Controllers/CycleResourceController.php:69
 * @route '/cycles/{number}/resources/{id}'
 */
    const destroyForm = (args: { number: string | number, id: string | number } | [number: string | number, id: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: destroy.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'DELETE',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Cycles\Http\Controllers\CycleResourceController::destroy
 * @see app/Modules/Cycles/Http/Controllers/CycleResourceController.php:69
 * @route '/cycles/{number}/resources/{id}'
 */
        destroyForm.delete = (args: { number: string | number, id: string | number } | [number: string | number, id: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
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