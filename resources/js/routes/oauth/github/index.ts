import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition } from './../../../wayfinder'
/**
* @see \App\Http\Controllers\Auth\GithubOAuthController::redirect
 * @see app/Http/Controllers/Auth/GithubOAuthController.php:27
 * @route '/gh/redirect'
 */
export const redirect = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: redirect.url(options),
    method: 'get',
})

redirect.definition = {
    methods: ["get","head"],
    url: '/gh/redirect',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Http\Controllers\Auth\GithubOAuthController::redirect
 * @see app/Http/Controllers/Auth/GithubOAuthController.php:27
 * @route '/gh/redirect'
 */
redirect.url = (options?: RouteQueryOptions) => {
    return redirect.definition.url + queryParams(options)
}

/**
* @see \App\Http\Controllers\Auth\GithubOAuthController::redirect
 * @see app/Http/Controllers/Auth/GithubOAuthController.php:27
 * @route '/gh/redirect'
 */
redirect.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: redirect.url(options),
    method: 'get',
})
/**
* @see \App\Http\Controllers\Auth\GithubOAuthController::redirect
 * @see app/Http/Controllers/Auth/GithubOAuthController.php:27
 * @route '/gh/redirect'
 */
redirect.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: redirect.url(options),
    method: 'head',
})

    /**
* @see \App\Http\Controllers\Auth\GithubOAuthController::redirect
 * @see app/Http/Controllers/Auth/GithubOAuthController.php:27
 * @route '/gh/redirect'
 */
    const redirectForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: redirect.url(options),
        method: 'get',
    })

            /**
* @see \App\Http\Controllers\Auth\GithubOAuthController::redirect
 * @see app/Http/Controllers/Auth/GithubOAuthController.php:27
 * @route '/gh/redirect'
 */
        redirectForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: redirect.url(options),
            method: 'get',
        })
            /**
* @see \App\Http\Controllers\Auth\GithubOAuthController::redirect
 * @see app/Http/Controllers/Auth/GithubOAuthController.php:27
 * @route '/gh/redirect'
 */
        redirectForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: redirect.url({
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    redirect.form = redirectForm
/**
* @see \App\Http\Controllers\Auth\GithubOAuthController::callback
 * @see app/Http/Controllers/Auth/GithubOAuthController.php:47
 * @route '/gh/callback'
 */
export const callback = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: callback.url(options),
    method: 'get',
})

callback.definition = {
    methods: ["get","head"],
    url: '/gh/callback',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Http\Controllers\Auth\GithubOAuthController::callback
 * @see app/Http/Controllers/Auth/GithubOAuthController.php:47
 * @route '/gh/callback'
 */
callback.url = (options?: RouteQueryOptions) => {
    return callback.definition.url + queryParams(options)
}

/**
* @see \App\Http\Controllers\Auth\GithubOAuthController::callback
 * @see app/Http/Controllers/Auth/GithubOAuthController.php:47
 * @route '/gh/callback'
 */
callback.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: callback.url(options),
    method: 'get',
})
/**
* @see \App\Http\Controllers\Auth\GithubOAuthController::callback
 * @see app/Http/Controllers/Auth/GithubOAuthController.php:47
 * @route '/gh/callback'
 */
callback.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: callback.url(options),
    method: 'head',
})

    /**
* @see \App\Http\Controllers\Auth\GithubOAuthController::callback
 * @see app/Http/Controllers/Auth/GithubOAuthController.php:47
 * @route '/gh/callback'
 */
    const callbackForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: callback.url(options),
        method: 'get',
    })

            /**
* @see \App\Http\Controllers\Auth\GithubOAuthController::callback
 * @see app/Http/Controllers/Auth/GithubOAuthController.php:47
 * @route '/gh/callback'
 */
        callbackForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: callback.url(options),
            method: 'get',
        })
            /**
* @see \App\Http\Controllers\Auth\GithubOAuthController::callback
 * @see app/Http/Controllers/Auth/GithubOAuthController.php:47
 * @route '/gh/callback'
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
/**
* @see \App\Http\Controllers\Auth\GithubOAuthController::disconnect
 * @see app/Http/Controllers/Auth/GithubOAuthController.php:133
 * @route '/gh/disconnect'
 */
export const disconnect = (options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: disconnect.url(options),
    method: 'delete',
})

disconnect.definition = {
    methods: ["delete"],
    url: '/gh/disconnect',
} satisfies RouteDefinition<["delete"]>

/**
* @see \App\Http\Controllers\Auth\GithubOAuthController::disconnect
 * @see app/Http/Controllers/Auth/GithubOAuthController.php:133
 * @route '/gh/disconnect'
 */
disconnect.url = (options?: RouteQueryOptions) => {
    return disconnect.definition.url + queryParams(options)
}

/**
* @see \App\Http\Controllers\Auth\GithubOAuthController::disconnect
 * @see app/Http/Controllers/Auth/GithubOAuthController.php:133
 * @route '/gh/disconnect'
 */
disconnect.delete = (options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: disconnect.url(options),
    method: 'delete',
})

    /**
* @see \App\Http\Controllers\Auth\GithubOAuthController::disconnect
 * @see app/Http/Controllers/Auth/GithubOAuthController.php:133
 * @route '/gh/disconnect'
 */
    const disconnectForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: disconnect.url({
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'DELETE',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Http\Controllers\Auth\GithubOAuthController::disconnect
 * @see app/Http/Controllers/Auth/GithubOAuthController.php:133
 * @route '/gh/disconnect'
 */
        disconnectForm.delete = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: disconnect.url({
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'DELETE',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    disconnect.form = disconnectForm
const github = {
    redirect: Object.assign(redirect, redirect),
callback: Object.assign(callback, callback),
disconnect: Object.assign(disconnect, disconnect),
}

export default github