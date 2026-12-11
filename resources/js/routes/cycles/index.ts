import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../wayfinder'
import resources from './resources'
/**
* @see \App\Modules\Cycles\Http\Controllers\CycleListController::index
 * @see app/Modules/Cycles/Http/Controllers/CycleListController.php:21
 * @route '/cycles'
 */
export const index = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/cycles',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Cycles\Http\Controllers\CycleListController::index
 * @see app/Modules/Cycles/Http/Controllers/CycleListController.php:21
 * @route '/cycles'
 */
index.url = (options?: RouteQueryOptions) => {
    return index.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Cycles\Http\Controllers\CycleListController::index
 * @see app/Modules/Cycles/Http/Controllers/CycleListController.php:21
 * @route '/cycles'
 */
index.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Cycles\Http\Controllers\CycleListController::index
 * @see app/Modules/Cycles/Http/Controllers/CycleListController.php:21
 * @route '/cycles'
 */
index.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Cycles\Http\Controllers\CycleListController::index
 * @see app/Modules/Cycles/Http/Controllers/CycleListController.php:21
 * @route '/cycles'
 */
    const indexForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: index.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Cycles\Http\Controllers\CycleListController::index
 * @see app/Modules/Cycles/Http/Controllers/CycleListController.php:21
 * @route '/cycles'
 */
        indexForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: index.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Cycles\Http\Controllers\CycleListController::index
 * @see app/Modules/Cycles/Http/Controllers/CycleListController.php:21
 * @route '/cycles'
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
* @see \App\Modules\Cycles\Http\Controllers\CycleDetailController::show
 * @see app/Modules/Cycles/Http/Controllers/CycleDetailController.php:32
 * @route '/cycles/{number}'
 */
export const show = (args: { number: string | number } | [number: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})

show.definition = {
    methods: ["get","head"],
    url: '/cycles/{number}',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Cycles\Http\Controllers\CycleDetailController::show
 * @see app/Modules/Cycles/Http/Controllers/CycleDetailController.php:32
 * @route '/cycles/{number}'
 */
show.url = (args: { number: string | number } | [number: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return show.definition.url
            .replace('{number}', parsedArgs.number.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Cycles\Http\Controllers\CycleDetailController::show
 * @see app/Modules/Cycles/Http/Controllers/CycleDetailController.php:32
 * @route '/cycles/{number}'
 */
show.get = (args: { number: string | number } | [number: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})
/**
* @see \App\Modules\Cycles\Http\Controllers\CycleDetailController::show
 * @see app/Modules/Cycles/Http/Controllers/CycleDetailController.php:32
 * @route '/cycles/{number}'
 */
show.head = (args: { number: string | number } | [number: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: show.url(args, options),
    method: 'head',
})

    /**
* @see \App\Modules\Cycles\Http\Controllers\CycleDetailController::show
 * @see app/Modules/Cycles/Http/Controllers/CycleDetailController.php:32
 * @route '/cycles/{number}'
 */
    const showForm = (args: { number: string | number } | [number: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: show.url(args, options),
        method: 'get',
    })

            /**
* @see \App\Modules\Cycles\Http\Controllers\CycleDetailController::show
 * @see app/Modules/Cycles/Http/Controllers/CycleDetailController.php:32
 * @route '/cycles/{number}'
 */
        showForm.get = (args: { number: string | number } | [number: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url(args, options),
            method: 'get',
        })
            /**
* @see \App\Modules\Cycles\Http\Controllers\CycleDetailController::show
 * @see app/Modules/Cycles/Http/Controllers/CycleDetailController.php:32
 * @route '/cycles/{number}'
 */
        showForm.head = (args: { number: string | number } | [number: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    show.form = showForm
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
const cycles = {
    index: Object.assign(index, index),
store: Object.assign(store, store),
show: Object.assign(show, show),
update: Object.assign(update, update),
resources: Object.assign(resources, resources),
}

export default cycles