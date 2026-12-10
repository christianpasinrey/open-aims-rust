import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition } from './../../wayfinder'
import developerE6a81d from './developer'
/**
* @see \Illuminate\Routing\RedirectController::__invoke
 * @see vendor/laravel/framework/src/Illuminate/Routing/RedirectController.php:19
 * @route '/settings/github'
 */
export const github = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: github.url(options),
    method: 'get',
})

github.definition = {
    methods: ["get","head","post","put","patch","delete","options"],
    url: '/settings/github',
} satisfies RouteDefinition<["get","head","post","put","patch","delete","options"]>

/**
* @see \Illuminate\Routing\RedirectController::__invoke
 * @see vendor/laravel/framework/src/Illuminate/Routing/RedirectController.php:19
 * @route '/settings/github'
 */
github.url = (options?: RouteQueryOptions) => {
    return github.definition.url + queryParams(options)
}

/**
* @see \Illuminate\Routing\RedirectController::__invoke
 * @see vendor/laravel/framework/src/Illuminate/Routing/RedirectController.php:19
 * @route '/settings/github'
 */
github.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: github.url(options),
    method: 'get',
})
/**
* @see \Illuminate\Routing\RedirectController::__invoke
 * @see vendor/laravel/framework/src/Illuminate/Routing/RedirectController.php:19
 * @route '/settings/github'
 */
github.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: github.url(options),
    method: 'head',
})
/**
* @see \Illuminate\Routing\RedirectController::__invoke
 * @see vendor/laravel/framework/src/Illuminate/Routing/RedirectController.php:19
 * @route '/settings/github'
 */
github.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: github.url(options),
    method: 'post',
})
/**
* @see \Illuminate\Routing\RedirectController::__invoke
 * @see vendor/laravel/framework/src/Illuminate/Routing/RedirectController.php:19
 * @route '/settings/github'
 */
github.put = (options?: RouteQueryOptions): RouteDefinition<'put'> => ({
    url: github.url(options),
    method: 'put',
})
/**
* @see \Illuminate\Routing\RedirectController::__invoke
 * @see vendor/laravel/framework/src/Illuminate/Routing/RedirectController.php:19
 * @route '/settings/github'
 */
github.patch = (options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: github.url(options),
    method: 'patch',
})
/**
* @see \Illuminate\Routing\RedirectController::__invoke
 * @see vendor/laravel/framework/src/Illuminate/Routing/RedirectController.php:19
 * @route '/settings/github'
 */
github.delete = (options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: github.url(options),
    method: 'delete',
})
/**
* @see \Illuminate\Routing\RedirectController::__invoke
 * @see vendor/laravel/framework/src/Illuminate/Routing/RedirectController.php:19
 * @route '/settings/github'
 */
github.options = (options?: RouteQueryOptions): RouteDefinition<'options'> => ({
    url: github.url(options),
    method: 'options',
})

    /**
* @see \Illuminate\Routing\RedirectController::__invoke
 * @see vendor/laravel/framework/src/Illuminate/Routing/RedirectController.php:19
 * @route '/settings/github'
 */
    const githubForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: github.url(options),
        method: 'get',
    })

            /**
* @see \Illuminate\Routing\RedirectController::__invoke
 * @see vendor/laravel/framework/src/Illuminate/Routing/RedirectController.php:19
 * @route '/settings/github'
 */
        githubForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: github.url(options),
            method: 'get',
        })
            /**
* @see \Illuminate\Routing\RedirectController::__invoke
 * @see vendor/laravel/framework/src/Illuminate/Routing/RedirectController.php:19
 * @route '/settings/github'
 */
        githubForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: github.url({
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
            /**
* @see \Illuminate\Routing\RedirectController::__invoke
 * @see vendor/laravel/framework/src/Illuminate/Routing/RedirectController.php:19
 * @route '/settings/github'
 */
        githubForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: github.url(options),
            method: 'post',
        })
            /**
* @see \Illuminate\Routing\RedirectController::__invoke
 * @see vendor/laravel/framework/src/Illuminate/Routing/RedirectController.php:19
 * @route '/settings/github'
 */
        githubForm.put = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: github.url({
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'PUT',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
            /**
* @see \Illuminate\Routing\RedirectController::__invoke
 * @see vendor/laravel/framework/src/Illuminate/Routing/RedirectController.php:19
 * @route '/settings/github'
 */
        githubForm.patch = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: github.url({
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'PATCH',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
            /**
* @see \Illuminate\Routing\RedirectController::__invoke
 * @see vendor/laravel/framework/src/Illuminate/Routing/RedirectController.php:19
 * @route '/settings/github'
 */
        githubForm.delete = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: github.url({
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'DELETE',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
            /**
* @see \Illuminate\Routing\RedirectController::__invoke
 * @see vendor/laravel/framework/src/Illuminate/Routing/RedirectController.php:19
 * @route '/settings/github'
 */
        githubForm.options = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: github.url({
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'OPTIONS',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    github.form = githubForm
/**
* @see \App\Http\Controllers\Settings\DeveloperController::developer
 * @see app/Http/Controllers/Settings/DeveloperController.php:23
 * @route '/settings/developer'
 */
export const developer = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: developer.url(options),
    method: 'get',
})

developer.definition = {
    methods: ["get","head"],
    url: '/settings/developer',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Http\Controllers\Settings\DeveloperController::developer
 * @see app/Http/Controllers/Settings/DeveloperController.php:23
 * @route '/settings/developer'
 */
developer.url = (options?: RouteQueryOptions) => {
    return developer.definition.url + queryParams(options)
}

/**
* @see \App\Http\Controllers\Settings\DeveloperController::developer
 * @see app/Http/Controllers/Settings/DeveloperController.php:23
 * @route '/settings/developer'
 */
developer.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: developer.url(options),
    method: 'get',
})
/**
* @see \App\Http\Controllers\Settings\DeveloperController::developer
 * @see app/Http/Controllers/Settings/DeveloperController.php:23
 * @route '/settings/developer'
 */
developer.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: developer.url(options),
    method: 'head',
})

    /**
* @see \App\Http\Controllers\Settings\DeveloperController::developer
 * @see app/Http/Controllers/Settings/DeveloperController.php:23
 * @route '/settings/developer'
 */
    const developerForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: developer.url(options),
        method: 'get',
    })

            /**
* @see \App\Http\Controllers\Settings\DeveloperController::developer
 * @see app/Http/Controllers/Settings/DeveloperController.php:23
 * @route '/settings/developer'
 */
        developerForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: developer.url(options),
            method: 'get',
        })
            /**
* @see \App\Http\Controllers\Settings\DeveloperController::developer
 * @see app/Http/Controllers/Settings/DeveloperController.php:23
 * @route '/settings/developer'
 */
        developerForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: developer.url({
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    developer.form = developerForm
const settings = {
    github: Object.assign(github, github),
developer: Object.assign(developer, developerE6a81d),
}

export default settings