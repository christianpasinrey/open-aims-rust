import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition } from './../../../../../../../wayfinder'
/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubIntegrationSettingsController::show
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubIntegrationSettingsController.php:29
 * @route '/workspace/github'
 */
export const show = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(options),
    method: 'get',
})

show.definition = {
    methods: ["get","head"],
    url: '/workspace/github',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubIntegrationSettingsController::show
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubIntegrationSettingsController.php:29
 * @route '/workspace/github'
 */
show.url = (options?: RouteQueryOptions) => {
    return show.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubIntegrationSettingsController::show
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubIntegrationSettingsController.php:29
 * @route '/workspace/github'
 */
show.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubIntegrationSettingsController::show
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubIntegrationSettingsController.php:29
 * @route '/workspace/github'
 */
show.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: show.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubIntegrationSettingsController::show
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubIntegrationSettingsController.php:29
 * @route '/workspace/github'
 */
    const showForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: show.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubIntegrationSettingsController::show
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubIntegrationSettingsController.php:29
 * @route '/workspace/github'
 */
        showForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubIntegrationSettingsController::show
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubIntegrationSettingsController.php:29
 * @route '/workspace/github'
 */
        showForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url({
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    show.form = showForm
const GithubIntegrationSettingsController = { show }

export default GithubIntegrationSettingsController