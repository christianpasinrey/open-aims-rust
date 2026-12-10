import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../wayfinder'
/**
* @see \App\Http\Controllers\Settings\DeveloperController::keepLatest
 * @see app/Http/Controllers/Settings/DeveloperController.php:135
 * @route '/settings/developer/clients/{clientId}/keep-latest'
 */
export const keepLatest = (args: { clientId: string | number } | [clientId: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: keepLatest.url(args, options),
    method: 'post',
})

keepLatest.definition = {
    methods: ["post"],
    url: '/settings/developer/clients/{clientId}/keep-latest',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Http\Controllers\Settings\DeveloperController::keepLatest
 * @see app/Http/Controllers/Settings/DeveloperController.php:135
 * @route '/settings/developer/clients/{clientId}/keep-latest'
 */
keepLatest.url = (args: { clientId: string | number } | [clientId: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return keepLatest.definition.url
            .replace('{clientId}', parsedArgs.clientId.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Settings\DeveloperController::keepLatest
 * @see app/Http/Controllers/Settings/DeveloperController.php:135
 * @route '/settings/developer/clients/{clientId}/keep-latest'
 */
keepLatest.post = (args: { clientId: string | number } | [clientId: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: keepLatest.url(args, options),
    method: 'post',
})

    /**
* @see \App\Http\Controllers\Settings\DeveloperController::keepLatest
 * @see app/Http/Controllers/Settings/DeveloperController.php:135
 * @route '/settings/developer/clients/{clientId}/keep-latest'
 */
    const keepLatestForm = (args: { clientId: string | number } | [clientId: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: keepLatest.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Http\Controllers\Settings\DeveloperController::keepLatest
 * @see app/Http/Controllers/Settings/DeveloperController.php:135
 * @route '/settings/developer/clients/{clientId}/keep-latest'
 */
        keepLatestForm.post = (args: { clientId: string | number } | [clientId: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: keepLatest.url(args, options),
            method: 'post',
        })
    
    keepLatest.form = keepLatestForm
/**
* @see \App\Http\Controllers\Settings\DeveloperController::revoke
 * @see app/Http/Controllers/Settings/DeveloperController.php:111
 * @route '/settings/developer/clients/{clientId}'
 */
export const revoke = (args: { clientId: string | number } | [clientId: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: revoke.url(args, options),
    method: 'delete',
})

revoke.definition = {
    methods: ["delete"],
    url: '/settings/developer/clients/{clientId}',
} satisfies RouteDefinition<["delete"]>

/**
* @see \App\Http\Controllers\Settings\DeveloperController::revoke
 * @see app/Http/Controllers/Settings/DeveloperController.php:111
 * @route '/settings/developer/clients/{clientId}'
 */
revoke.url = (args: { clientId: string | number } | [clientId: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return revoke.definition.url
            .replace('{clientId}', parsedArgs.clientId.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Settings\DeveloperController::revoke
 * @see app/Http/Controllers/Settings/DeveloperController.php:111
 * @route '/settings/developer/clients/{clientId}'
 */
revoke.delete = (args: { clientId: string | number } | [clientId: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: revoke.url(args, options),
    method: 'delete',
})

    /**
* @see \App\Http\Controllers\Settings\DeveloperController::revoke
 * @see app/Http/Controllers/Settings/DeveloperController.php:111
 * @route '/settings/developer/clients/{clientId}'
 */
    const revokeForm = (args: { clientId: string | number } | [clientId: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: revoke.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'DELETE',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Http\Controllers\Settings\DeveloperController::revoke
 * @see app/Http/Controllers/Settings/DeveloperController.php:111
 * @route '/settings/developer/clients/{clientId}'
 */
        revokeForm.delete = (args: { clientId: string | number } | [clientId: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: revoke.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'DELETE',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    revoke.form = revokeForm
const client = {
    keepLatest: Object.assign(keepLatest, keepLatest),
revoke: Object.assign(revoke, revoke),
}

export default client