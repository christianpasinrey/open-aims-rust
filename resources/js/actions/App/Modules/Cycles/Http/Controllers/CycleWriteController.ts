import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Cycles\Http\Controllers\CycleWriteController::store
 * @see app/Modules/Cycles/Http/Controllers/CycleWriteController.php:24
 * @route '/cycles'
 */
export const store = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/cycles',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Cycles\Http\Controllers\CycleWriteController::store
 * @see app/Modules/Cycles/Http/Controllers/CycleWriteController.php:24
 * @route '/cycles'
 */
store.url = (options?: RouteQueryOptions) => {
    return store.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Cycles\Http\Controllers\CycleWriteController::store
 * @see app/Modules/Cycles/Http/Controllers/CycleWriteController.php:24
 * @route '/cycles'
 */
store.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

    /**
* @see \App\Modules\Cycles\Http\Controllers\CycleWriteController::store
 * @see app/Modules/Cycles/Http/Controllers/CycleWriteController.php:24
 * @route '/cycles'
 */
    const storeForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: store.url(options),
        method: 'post',
    })

            /**
* @see \App\Modules\Cycles\Http\Controllers\CycleWriteController::store
 * @see app/Modules/Cycles/Http/Controllers/CycleWriteController.php:24
 * @route '/cycles'
 */
        storeForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: store.url(options),
            method: 'post',
        })
    
    store.form = storeForm
/**
* @see \App\Modules\Cycles\Http\Controllers\CycleWriteController::update
 * @see app/Modules/Cycles/Http/Controllers/CycleWriteController.php:67
 * @route '/cycles/{number}'
 */
export const update = (args: { number: string | number } | [number: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

update.definition = {
    methods: ["patch"],
    url: '/cycles/{number}',
} satisfies RouteDefinition<["patch"]>

/**
* @see \App\Modules\Cycles\Http\Controllers\CycleWriteController::update
 * @see app/Modules/Cycles/Http/Controllers/CycleWriteController.php:67
 * @route '/cycles/{number}'
 */
update.url = (args: { number: string | number } | [number: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return update.definition.url
            .replace('{number}', parsedArgs.number.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Cycles\Http\Controllers\CycleWriteController::update
 * @see app/Modules/Cycles/Http/Controllers/CycleWriteController.php:67
 * @route '/cycles/{number}'
 */
update.patch = (args: { number: string | number } | [number: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

    /**
* @see \App\Modules\Cycles\Http\Controllers\CycleWriteController::update
 * @see app/Modules/Cycles/Http/Controllers/CycleWriteController.php:67
 * @route '/cycles/{number}'
 */
    const updateForm = (args: { number: string | number } | [number: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: update.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'PATCH',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Cycles\Http\Controllers\CycleWriteController::update
 * @see app/Modules/Cycles/Http/Controllers/CycleWriteController.php:67
 * @route '/cycles/{number}'
 */
        updateForm.patch = (args: { number: string | number } | [number: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: update.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'PATCH',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    update.form = updateForm
const CycleWriteController = { store, update }

export default CycleWriteController