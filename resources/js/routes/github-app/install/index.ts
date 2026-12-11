import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition } from './../../../wayfinder'
/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::callback
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:43
 * @route '/gh/install/callback'
 */
export const callback = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: callback.url(options),
    method: 'get',
})

callback.definition = {
    methods: ["get","head"],
    url: '/gh/install/callback',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::callback
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:43
 * @route '/gh/install/callback'
 */
callback.url = (options?: RouteQueryOptions) => {
    return callback.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::callback
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:43
 * @route '/gh/install/callback'
 */
callback.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: callback.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::callback
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:43
 * @route '/gh/install/callback'
 */
callback.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: callback.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::callback
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:43
 * @route '/gh/install/callback'
 */
    const callbackForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: callback.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::callback
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:43
 * @route '/gh/install/callback'
 */
        callbackForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: callback.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::callback
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:43
 * @route '/gh/install/callback'
 */
        callbackForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: callback.url({
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    callback.form = callbackForm
const install = {
    callback: Object.assign(callback, callback),
}

export default install