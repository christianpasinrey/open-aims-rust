import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::store
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:28
 * @route '/workspaces'
 */
export const store = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/workspaces',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::store
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:28
 * @route '/workspaces'
 */
store.url = (options?: RouteQueryOptions) => {
    return store.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::store
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:28
 * @route '/workspaces'
 */
store.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

    /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::store
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:28
 * @route '/workspaces'
 */
    const storeForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: store.url(options),
        method: 'post',
    })

            /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::store
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:28
 * @route '/workspaces'
 */
        storeForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: store.url(options),
            method: 'post',
        })
    
    store.form = storeForm
/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::switchMethod
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:129
 * @route '/workspace/switch'
 */
export const switchMethod = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: switchMethod.url(options),
    method: 'post',
})

switchMethod.definition = {
    methods: ["post"],
    url: '/workspace/switch',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::switchMethod
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:129
 * @route '/workspace/switch'
 */
switchMethod.url = (options?: RouteQueryOptions) => {
    return switchMethod.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::switchMethod
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:129
 * @route '/workspace/switch'
 */
switchMethod.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: switchMethod.url(options),
    method: 'post',
})

    /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::switchMethod
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:129
 * @route '/workspace/switch'
 */
    const switchMethodForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: switchMethod.url(options),
        method: 'post',
    })

            /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::switchMethod
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:129
 * @route '/workspace/switch'
 */
        switchMethodForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: switchMethod.url(options),
            method: 'post',
        })
    
    switchMethod.form = switchMethodForm
/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::update
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:62
 * @route '/workspace/{slug}'
 */
export const update = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

update.definition = {
    methods: ["patch"],
    url: '/workspace/{slug}',
} satisfies RouteDefinition<["patch"]>

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::update
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:62
 * @route '/workspace/{slug}'
 */
update.url = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { slug: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    slug: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        slug: args.slug,
                }

    return update.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::update
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:62
 * @route '/workspace/{slug}'
 */
update.patch = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

    /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::update
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:62
 * @route '/workspace/{slug}'
 */
    const updateForm = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: update.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'PATCH',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::update
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:62
 * @route '/workspace/{slug}'
 */
        updateForm.patch = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: update.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'PATCH',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    update.form = updateForm
const WorkspaceWriteController = { store, switchMethod, update, switch: switchMethod }

export default WorkspaceWriteController