import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Teams\Http\Controllers\TeamWriteController::store
 * @see app/Modules/Teams/Http/Controllers/TeamWriteController.php:24
 * @route '/teams'
 */
export const store = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/teams',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Teams\Http\Controllers\TeamWriteController::store
 * @see app/Modules/Teams/Http/Controllers/TeamWriteController.php:24
 * @route '/teams'
 */
store.url = (options?: RouteQueryOptions) => {
    return store.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Teams\Http\Controllers\TeamWriteController::store
 * @see app/Modules/Teams/Http/Controllers/TeamWriteController.php:24
 * @route '/teams'
 */
store.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

    /**
* @see \App\Modules\Teams\Http\Controllers\TeamWriteController::store
 * @see app/Modules/Teams/Http/Controllers/TeamWriteController.php:24
 * @route '/teams'
 */
    const storeForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: store.url(options),
        method: 'post',
    })

            /**
* @see \App\Modules\Teams\Http\Controllers\TeamWriteController::store
 * @see app/Modules/Teams/Http/Controllers/TeamWriteController.php:24
 * @route '/teams'
 */
        storeForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: store.url(options),
            method: 'post',
        })
    
    store.form = storeForm
/**
* @see \App\Modules\Teams\Http\Controllers\TeamWriteController::update
 * @see app/Modules/Teams/Http/Controllers/TeamWriteController.php:59
 * @route '/teams/{key}'
 */
export const update = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

update.definition = {
    methods: ["patch"],
    url: '/teams/{key}',
} satisfies RouteDefinition<["patch"]>

/**
* @see \App\Modules\Teams\Http\Controllers\TeamWriteController::update
 * @see app/Modules/Teams/Http/Controllers/TeamWriteController.php:59
 * @route '/teams/{key}'
 */
update.url = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return update.definition.url
            .replace('{key}', parsedArgs.key.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Teams\Http\Controllers\TeamWriteController::update
 * @see app/Modules/Teams/Http/Controllers/TeamWriteController.php:59
 * @route '/teams/{key}'
 */
update.patch = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

    /**
* @see \App\Modules\Teams\Http\Controllers\TeamWriteController::update
 * @see app/Modules/Teams/Http/Controllers/TeamWriteController.php:59
 * @route '/teams/{key}'
 */
    const updateForm = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: update.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'PATCH',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Teams\Http\Controllers\TeamWriteController::update
 * @see app/Modules/Teams/Http/Controllers/TeamWriteController.php:59
 * @route '/teams/{key}'
 */
        updateForm.patch = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: update.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'PATCH',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    update.form = updateForm
const TeamWriteController = { store, update }

export default TeamWriteController