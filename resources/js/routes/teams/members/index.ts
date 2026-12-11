import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../wayfinder'
/**
* @see \App\Modules\Teams\Http\Controllers\TeamMemberWriteController::store
 * @see app/Modules/Teams/Http/Controllers/TeamMemberWriteController.php:19
 * @route '/teams/{key}/members'
 */
export const store = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(args, options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/teams/{key}/members',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Teams\Http\Controllers\TeamMemberWriteController::store
 * @see app/Modules/Teams/Http/Controllers/TeamMemberWriteController.php:19
 * @route '/teams/{key}/members'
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
* @see \App\Modules\Teams\Http\Controllers\TeamMemberWriteController::store
 * @see app/Modules/Teams/Http/Controllers/TeamMemberWriteController.php:19
 * @route '/teams/{key}/members'
 */
store.post = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(args, options),
    method: 'post',
})

    /**
* @see \App\Modules\Teams\Http\Controllers\TeamMemberWriteController::store
 * @see app/Modules/Teams/Http/Controllers/TeamMemberWriteController.php:19
 * @route '/teams/{key}/members'
 */
    const storeForm = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: store.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Modules\Teams\Http\Controllers\TeamMemberWriteController::store
 * @see app/Modules/Teams/Http/Controllers/TeamMemberWriteController.php:19
 * @route '/teams/{key}/members'
 */
        storeForm.post = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: store.url(args, options),
            method: 'post',
        })
    
    store.form = storeForm
/**
* @see \App\Modules\Teams\Http\Controllers\TeamMemberWriteController::destroy
 * @see app/Modules/Teams/Http/Controllers/TeamMemberWriteController.php:46
 * @route '/teams/{key}/members/{userId}'
 */
export const destroy = (args: { key: string | number, userId: string | number } | [key: string | number, userId: string | number ], options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

destroy.definition = {
    methods: ["delete"],
    url: '/teams/{key}/members/{userId}',
} satisfies RouteDefinition<["delete"]>

/**
* @see \App\Modules\Teams\Http\Controllers\TeamMemberWriteController::destroy
 * @see app/Modules/Teams/Http/Controllers/TeamMemberWriteController.php:46
 * @route '/teams/{key}/members/{userId}'
 */
destroy.url = (args: { key: string | number, userId: string | number } | [key: string | number, userId: string | number ], options?: RouteQueryOptions) => {
    if (Array.isArray(args)) {
        args = {
                    key: args[0],
                    userId: args[1],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        key: args.key,
                                userId: args.userId,
                }

    return destroy.definition.url
            .replace('{key}', parsedArgs.key.toString())
            .replace('{userId}', parsedArgs.userId.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Teams\Http\Controllers\TeamMemberWriteController::destroy
 * @see app/Modules/Teams/Http/Controllers/TeamMemberWriteController.php:46
 * @route '/teams/{key}/members/{userId}'
 */
destroy.delete = (args: { key: string | number, userId: string | number } | [key: string | number, userId: string | number ], options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

    /**
* @see \App\Modules\Teams\Http\Controllers\TeamMemberWriteController::destroy
 * @see app/Modules/Teams/Http/Controllers/TeamMemberWriteController.php:46
 * @route '/teams/{key}/members/{userId}'
 */
    const destroyForm = (args: { key: string | number, userId: string | number } | [key: string | number, userId: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: destroy.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'DELETE',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Teams\Http\Controllers\TeamMemberWriteController::destroy
 * @see app/Modules/Teams/Http/Controllers/TeamMemberWriteController.php:46
 * @route '/teams/{key}/members/{userId}'
 */
        destroyForm.delete = (args: { key: string | number, userId: string | number } | [key: string | number, userId: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: destroy.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'DELETE',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    destroy.form = destroyForm
const members = {
    store: Object.assign(store, store),
destroy: Object.assign(destroy, destroy),
}

export default members