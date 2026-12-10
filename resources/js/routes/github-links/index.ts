import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../wayfinder'
/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubLinkController::store
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubLinkController.php:37
 * @route '/github-links'
 */
export const store = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/github-links',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubLinkController::store
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubLinkController.php:37
 * @route '/github-links'
 */
store.url = (options?: RouteQueryOptions) => {
    return store.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubLinkController::store
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubLinkController.php:37
 * @route '/github-links'
 */
store.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

    /**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubLinkController::store
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubLinkController.php:37
 * @route '/github-links'
 */
    const storeForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: store.url(options),
        method: 'post',
    })

            /**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubLinkController::store
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubLinkController.php:37
 * @route '/github-links'
 */
        storeForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: store.url(options),
            method: 'post',
        })
    
    store.form = storeForm
/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubLinkController::destroy
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubLinkController.php:93
 * @route '/github-links/{id}'
 */
export const destroy = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

destroy.definition = {
    methods: ["delete"],
    url: '/github-links/{id}',
} satisfies RouteDefinition<["delete"]>

/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubLinkController::destroy
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubLinkController.php:93
 * @route '/github-links/{id}'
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
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubLinkController::destroy
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubLinkController.php:93
 * @route '/github-links/{id}'
 */
destroy.delete = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

    /**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubLinkController::destroy
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubLinkController.php:93
 * @route '/github-links/{id}'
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
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubLinkController::destroy
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubLinkController.php:93
 * @route '/github-links/{id}'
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
const githubLinks = {
    store: Object.assign(store, store),
destroy: Object.assign(destroy, destroy),
}

export default githubLinks