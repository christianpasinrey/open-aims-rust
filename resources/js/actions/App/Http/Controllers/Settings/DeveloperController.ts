import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../wayfinder'
/**
* @see \App\Http\Controllers\Settings\DeveloperController::show
 * @see app/Http/Controllers/Settings/DeveloperController.php:23
 * @route '/settings/developer'
 */
export const show = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(options),
    method: 'get',
})

show.definition = {
    methods: ["get","head"],
    url: '/settings/developer',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Http\Controllers\Settings\DeveloperController::show
 * @see app/Http/Controllers/Settings/DeveloperController.php:23
 * @route '/settings/developer'
 */
show.url = (options?: RouteQueryOptions) => {
    return show.definition.url + queryParams(options)
}

/**
* @see \App\Http\Controllers\Settings\DeveloperController::show
 * @see app/Http/Controllers/Settings/DeveloperController.php:23
 * @route '/settings/developer'
 */
show.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(options),
    method: 'get',
})
/**
* @see \App\Http\Controllers\Settings\DeveloperController::show
 * @see app/Http/Controllers/Settings/DeveloperController.php:23
 * @route '/settings/developer'
 */
show.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: show.url(options),
    method: 'head',
})

    /**
* @see \App\Http\Controllers\Settings\DeveloperController::show
 * @see app/Http/Controllers/Settings/DeveloperController.php:23
 * @route '/settings/developer'
 */
    const showForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: show.url(options),
        method: 'get',
    })

            /**
* @see \App\Http\Controllers\Settings\DeveloperController::show
 * @see app/Http/Controllers/Settings/DeveloperController.php:23
 * @route '/settings/developer'
 */
        showForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url(options),
            method: 'get',
        })
            /**
* @see \App\Http\Controllers\Settings\DeveloperController::show
 * @see app/Http/Controllers/Settings/DeveloperController.php:23
 * @route '/settings/developer'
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
/**
* @see \App\Http\Controllers\Settings\DeveloperController::keepLatestPerClient
 * @see app/Http/Controllers/Settings/DeveloperController.php:170
 * @route '/settings/developer/clients/dedupe'
 */
export const keepLatestPerClient = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: keepLatestPerClient.url(options),
    method: 'post',
})

keepLatestPerClient.definition = {
    methods: ["post"],
    url: '/settings/developer/clients/dedupe',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Http\Controllers\Settings\DeveloperController::keepLatestPerClient
 * @see app/Http/Controllers/Settings/DeveloperController.php:170
 * @route '/settings/developer/clients/dedupe'
 */
keepLatestPerClient.url = (options?: RouteQueryOptions) => {
    return keepLatestPerClient.definition.url + queryParams(options)
}

/**
* @see \App\Http\Controllers\Settings\DeveloperController::keepLatestPerClient
 * @see app/Http/Controllers/Settings/DeveloperController.php:170
 * @route '/settings/developer/clients/dedupe'
 */
keepLatestPerClient.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: keepLatestPerClient.url(options),
    method: 'post',
})

    /**
* @see \App\Http\Controllers\Settings\DeveloperController::keepLatestPerClient
 * @see app/Http/Controllers/Settings/DeveloperController.php:170
 * @route '/settings/developer/clients/dedupe'
 */
    const keepLatestPerClientForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: keepLatestPerClient.url(options),
        method: 'post',
    })

            /**
* @see \App\Http\Controllers\Settings\DeveloperController::keepLatestPerClient
 * @see app/Http/Controllers/Settings/DeveloperController.php:170
 * @route '/settings/developer/clients/dedupe'
 */
        keepLatestPerClientForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: keepLatestPerClient.url(options),
            method: 'post',
        })
    
    keepLatestPerClient.form = keepLatestPerClientForm
/**
* @see \App\Http\Controllers\Settings\DeveloperController::keepLatestForClient
 * @see app/Http/Controllers/Settings/DeveloperController.php:135
 * @route '/settings/developer/clients/{clientId}/keep-latest'
 */
export const keepLatestForClient = (args: { clientId: string | number } | [clientId: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: keepLatestForClient.url(args, options),
    method: 'post',
})

keepLatestForClient.definition = {
    methods: ["post"],
    url: '/settings/developer/clients/{clientId}/keep-latest',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Http\Controllers\Settings\DeveloperController::keepLatestForClient
 * @see app/Http/Controllers/Settings/DeveloperController.php:135
 * @route '/settings/developer/clients/{clientId}/keep-latest'
 */
keepLatestForClient.url = (args: { clientId: string | number } | [clientId: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { clientId: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    clientId: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        clientId: args.clientId,
                }

    return keepLatestForClient.definition.url
            .replace('{clientId}', parsedArgs.clientId.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Settings\DeveloperController::keepLatestForClient
 * @see app/Http/Controllers/Settings/DeveloperController.php:135
 * @route '/settings/developer/clients/{clientId}/keep-latest'
 */
keepLatestForClient.post = (args: { clientId: string | number } | [clientId: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: keepLatestForClient.url(args, options),
    method: 'post',
})

    /**
* @see \App\Http\Controllers\Settings\DeveloperController::keepLatestForClient
 * @see app/Http/Controllers/Settings/DeveloperController.php:135
 * @route '/settings/developer/clients/{clientId}/keep-latest'
 */
    const keepLatestForClientForm = (args: { clientId: string | number } | [clientId: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: keepLatestForClient.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Http\Controllers\Settings\DeveloperController::keepLatestForClient
 * @see app/Http/Controllers/Settings/DeveloperController.php:135
 * @route '/settings/developer/clients/{clientId}/keep-latest'
 */
        keepLatestForClientForm.post = (args: { clientId: string | number } | [clientId: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: keepLatestForClient.url(args, options),
            method: 'post',
        })
    
    keepLatestForClient.form = keepLatestForClientForm
/**
* @see \App\Http\Controllers\Settings\DeveloperController::revokeClient
 * @see app/Http/Controllers/Settings/DeveloperController.php:111
 * @route '/settings/developer/clients/{clientId}'
 */
export const revokeClient = (args: { clientId: string | number } | [clientId: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: revokeClient.url(args, options),
    method: 'delete',
})

revokeClient.definition = {
    methods: ["delete"],
    url: '/settings/developer/clients/{clientId}',
} satisfies RouteDefinition<["delete"]>

/**
* @see \App\Http\Controllers\Settings\DeveloperController::revokeClient
 * @see app/Http/Controllers/Settings/DeveloperController.php:111
 * @route '/settings/developer/clients/{clientId}'
 */
revokeClient.url = (args: { clientId: string | number } | [clientId: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { clientId: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    clientId: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        clientId: args.clientId,
                }

    return revokeClient.definition.url
            .replace('{clientId}', parsedArgs.clientId.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Settings\DeveloperController::revokeClient
 * @see app/Http/Controllers/Settings/DeveloperController.php:111
 * @route '/settings/developer/clients/{clientId}'
 */
revokeClient.delete = (args: { clientId: string | number } | [clientId: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: revokeClient.url(args, options),
    method: 'delete',
})

    /**
* @see \App\Http\Controllers\Settings\DeveloperController::revokeClient
 * @see app/Http/Controllers/Settings/DeveloperController.php:111
 * @route '/settings/developer/clients/{clientId}'
 */
    const revokeClientForm = (args: { clientId: string | number } | [clientId: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: revokeClient.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'DELETE',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Http\Controllers\Settings\DeveloperController::revokeClient
 * @see app/Http/Controllers/Settings/DeveloperController.php:111
 * @route '/settings/developer/clients/{clientId}'
 */
        revokeClientForm.delete = (args: { clientId: string | number } | [clientId: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: revokeClient.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'DELETE',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    revokeClient.form = revokeClientForm
const DeveloperController = { show, keepLatestPerClient, keepLatestForClient, revokeClient }

export default DeveloperController