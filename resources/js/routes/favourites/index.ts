import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../wayfinder'
/**
* @see \App\Modules\Favourites\Http\Controllers\FavouriteController::toggle
 * @see app/Modules/Favourites/Http/Controllers/FavouriteController.php:24
 * @route '/favourites/toggle'
 */
export const toggle = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: toggle.url(options),
    method: 'post',
})

toggle.definition = {
    methods: ["post"],
    url: '/favourites/toggle',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Favourites\Http\Controllers\FavouriteController::toggle
 * @see app/Modules/Favourites/Http/Controllers/FavouriteController.php:24
 * @route '/favourites/toggle'
 */
toggle.url = (options?: RouteQueryOptions) => {
    return toggle.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Favourites\Http\Controllers\FavouriteController::toggle
 * @see app/Modules/Favourites/Http/Controllers/FavouriteController.php:24
 * @route '/favourites/toggle'
 */
toggle.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: toggle.url(options),
    method: 'post',
})

    /**
* @see \App\Modules\Favourites\Http\Controllers\FavouriteController::toggle
 * @see app/Modules/Favourites/Http/Controllers/FavouriteController.php:24
 * @route '/favourites/toggle'
 */
    const toggleForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: toggle.url(options),
        method: 'post',
    })

            /**
* @see \App\Modules\Favourites\Http\Controllers\FavouriteController::toggle
 * @see app/Modules/Favourites/Http/Controllers/FavouriteController.php:24
 * @route '/favourites/toggle'
 */
        toggleForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: toggle.url(options),
            method: 'post',
        })
    
    toggle.form = toggleForm
/**
* @see \App\Modules\Favourites\Http\Controllers\FavouriteController::update
 * @see app/Modules/Favourites/Http/Controllers/FavouriteController.php:99
 * @route '/favourites/{id}'
 */
export const update = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

update.definition = {
    methods: ["patch"],
    url: '/favourites/{id}',
} satisfies RouteDefinition<["patch"]>

/**
* @see \App\Modules\Favourites\Http\Controllers\FavouriteController::update
 * @see app/Modules/Favourites/Http/Controllers/FavouriteController.php:99
 * @route '/favourites/{id}'
 */
update.url = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { id: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    id: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        id: args.id,
                }

    return update.definition.url
            .replace('{id}', parsedArgs.id.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Favourites\Http\Controllers\FavouriteController::update
 * @see app/Modules/Favourites/Http/Controllers/FavouriteController.php:99
 * @route '/favourites/{id}'
 */
update.patch = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

    /**
* @see \App\Modules\Favourites\Http\Controllers\FavouriteController::update
 * @see app/Modules/Favourites/Http/Controllers/FavouriteController.php:99
 * @route '/favourites/{id}'
 */
    const updateForm = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: update.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'PATCH',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Favourites\Http\Controllers\FavouriteController::update
 * @see app/Modules/Favourites/Http/Controllers/FavouriteController.php:99
 * @route '/favourites/{id}'
 */
        updateForm.patch = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: update.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'PATCH',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    update.form = updateForm
/**
* @see \App\Modules\Favourites\Http\Controllers\FavouriteController::destroy
 * @see app/Modules/Favourites/Http/Controllers/FavouriteController.php:115
 * @route '/favourites/{id}'
 */
export const destroy = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

destroy.definition = {
    methods: ["delete"],
    url: '/favourites/{id}',
} satisfies RouteDefinition<["delete"]>

/**
* @see \App\Modules\Favourites\Http\Controllers\FavouriteController::destroy
 * @see app/Modules/Favourites/Http/Controllers/FavouriteController.php:115
 * @route '/favourites/{id}'
 */
destroy.url = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { id: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    id: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        id: args.id,
                }

    return destroy.definition.url
            .replace('{id}', parsedArgs.id.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Favourites\Http\Controllers\FavouriteController::destroy
 * @see app/Modules/Favourites/Http/Controllers/FavouriteController.php:115
 * @route '/favourites/{id}'
 */
destroy.delete = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

    /**
* @see \App\Modules\Favourites\Http\Controllers\FavouriteController::destroy
 * @see app/Modules/Favourites/Http/Controllers/FavouriteController.php:115
 * @route '/favourites/{id}'
 */
    const destroyForm = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: destroy.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'DELETE',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Favourites\Http\Controllers\FavouriteController::destroy
 * @see app/Modules/Favourites/Http/Controllers/FavouriteController.php:115
 * @route '/favourites/{id}'
 */
        destroyForm.delete = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: destroy.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'DELETE',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    destroy.form = destroyForm
const favourites = {
    toggle: Object.assign(toggle, toggle),
update: Object.assign(update, update),
destroy: Object.assign(destroy, destroy),
}

export default favourites