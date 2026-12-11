import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Views\Http\Controllers\IssueViewWriteController::store
 * @see app/Modules/Views/Http/Controllers/IssueViewWriteController.php:16
 * @route '/views'
 */
export const store = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/views',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Views\Http\Controllers\IssueViewWriteController::store
 * @see app/Modules/Views/Http/Controllers/IssueViewWriteController.php:16
 * @route '/views'
 */
store.url = (options?: RouteQueryOptions) => {
    return store.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Views\Http\Controllers\IssueViewWriteController::store
 * @see app/Modules/Views/Http/Controllers/IssueViewWriteController.php:16
 * @route '/views'
 */
store.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

    /**
* @see \App\Modules\Views\Http\Controllers\IssueViewWriteController::store
 * @see app/Modules/Views/Http/Controllers/IssueViewWriteController.php:16
 * @route '/views'
 */
    const storeForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: store.url(options),
        method: 'post',
    })

            /**
* @see \App\Modules\Views\Http\Controllers\IssueViewWriteController::store
 * @see app/Modules/Views/Http/Controllers/IssueViewWriteController.php:16
 * @route '/views'
 */
        storeForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: store.url(options),
            method: 'post',
        })
    
    store.form = storeForm
/**
* @see \App\Modules\Views\Http\Controllers\IssueViewWriteController::update
 * @see app/Modules/Views/Http/Controllers/IssueViewWriteController.php:55
 * @route '/views/{view}'
 */
export const update = (args: { view: string | number } | [view: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

update.definition = {
    methods: ["patch"],
    url: '/views/{view}',
} satisfies RouteDefinition<["patch"]>

/**
* @see \App\Modules\Views\Http\Controllers\IssueViewWriteController::update
 * @see app/Modules/Views/Http/Controllers/IssueViewWriteController.php:55
 * @route '/views/{view}'
 */
update.url = (args: { view: string | number } | [view: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { view: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    view: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        view: args.view,
                }

    return update.definition.url
            .replace('{view}', parsedArgs.view.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Views\Http\Controllers\IssueViewWriteController::update
 * @see app/Modules/Views/Http/Controllers/IssueViewWriteController.php:55
 * @route '/views/{view}'
 */
update.patch = (args: { view: string | number } | [view: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

    /**
* @see \App\Modules\Views\Http\Controllers\IssueViewWriteController::update
 * @see app/Modules/Views/Http/Controllers/IssueViewWriteController.php:55
 * @route '/views/{view}'
 */
    const updateForm = (args: { view: string | number } | [view: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: update.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'PATCH',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Views\Http\Controllers\IssueViewWriteController::update
 * @see app/Modules/Views/Http/Controllers/IssueViewWriteController.php:55
 * @route '/views/{view}'
 */
        updateForm.patch = (args: { view: string | number } | [view: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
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
* @see \App\Modules\Views\Http\Controllers\IssueViewWriteController::destroy
 * @see app/Modules/Views/Http/Controllers/IssueViewWriteController.php:87
 * @route '/views/{view}'
 */
export const destroy = (args: { view: string | number } | [view: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

destroy.definition = {
    methods: ["delete"],
    url: '/views/{view}',
} satisfies RouteDefinition<["delete"]>

/**
* @see \App\Modules\Views\Http\Controllers\IssueViewWriteController::destroy
 * @see app/Modules/Views/Http/Controllers/IssueViewWriteController.php:87
 * @route '/views/{view}'
 */
destroy.url = (args: { view: string | number } | [view: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { view: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    view: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        view: args.view,
                }

    return destroy.definition.url
            .replace('{view}', parsedArgs.view.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Views\Http\Controllers\IssueViewWriteController::destroy
 * @see app/Modules/Views/Http/Controllers/IssueViewWriteController.php:87
 * @route '/views/{view}'
 */
destroy.delete = (args: { view: string | number } | [view: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

    /**
* @see \App\Modules\Views\Http\Controllers\IssueViewWriteController::destroy
 * @see app/Modules/Views/Http/Controllers/IssueViewWriteController.php:87
 * @route '/views/{view}'
 */
    const destroyForm = (args: { view: string | number } | [view: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: destroy.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'DELETE',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Views\Http\Controllers\IssueViewWriteController::destroy
 * @see app/Modules/Views/Http/Controllers/IssueViewWriteController.php:87
 * @route '/views/{view}'
 */
        destroyForm.delete = (args: { view: string | number } | [view: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: destroy.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'DELETE',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    destroy.form = destroyForm
/**
* @see \App\Modules\Views\Http\Controllers\IssueViewWriteController::favorite
 * @see app/Modules/Views/Http/Controllers/IssueViewWriteController.php:95
 * @route '/views/{view}/favorite'
 */
export const favorite = (args: { view: string | number } | [view: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: favorite.url(args, options),
    method: 'post',
})

favorite.definition = {
    methods: ["post"],
    url: '/views/{view}/favorite',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Views\Http\Controllers\IssueViewWriteController::favorite
 * @see app/Modules/Views/Http/Controllers/IssueViewWriteController.php:95
 * @route '/views/{view}/favorite'
 */
favorite.url = (args: { view: string | number } | [view: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { view: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    view: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        view: args.view,
                }

    return favorite.definition.url
            .replace('{view}', parsedArgs.view.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Views\Http\Controllers\IssueViewWriteController::favorite
 * @see app/Modules/Views/Http/Controllers/IssueViewWriteController.php:95
 * @route '/views/{view}/favorite'
 */
favorite.post = (args: { view: string | number } | [view: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: favorite.url(args, options),
    method: 'post',
})

    /**
* @see \App\Modules\Views\Http\Controllers\IssueViewWriteController::favorite
 * @see app/Modules/Views/Http/Controllers/IssueViewWriteController.php:95
 * @route '/views/{view}/favorite'
 */
    const favoriteForm = (args: { view: string | number } | [view: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: favorite.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Modules\Views\Http\Controllers\IssueViewWriteController::favorite
 * @see app/Modules/Views/Http/Controllers/IssueViewWriteController.php:95
 * @route '/views/{view}/favorite'
 */
        favoriteForm.post = (args: { view: string | number } | [view: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: favorite.url(args, options),
            method: 'post',
        })
    
    favorite.form = favoriteForm
const IssueViewWriteController = { store, update, destroy, favorite }

export default IssueViewWriteController