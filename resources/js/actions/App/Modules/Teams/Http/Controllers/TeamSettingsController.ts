import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Teams\Http\Controllers\TeamSettingsController::index
 * @see app/Modules/Teams/Http/Controllers/TeamSettingsController.php:18
 * @route '/teams/{key}/settings'
 */
export const index = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(args, options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/teams/{key}/settings',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Teams\Http\Controllers\TeamSettingsController::index
 * @see app/Modules/Teams/Http/Controllers/TeamSettingsController.php:18
 * @route '/teams/{key}/settings'
 */
index.url = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { key: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    key: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        key: args.key,
                }

    return index.definition.url
            .replace('{key}', parsedArgs.key.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Teams\Http\Controllers\TeamSettingsController::index
 * @see app/Modules/Teams/Http/Controllers/TeamSettingsController.php:18
 * @route '/teams/{key}/settings'
 */
index.get = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(args, options),
    method: 'get',
})
/**
* @see \App\Modules\Teams\Http\Controllers\TeamSettingsController::index
 * @see app/Modules/Teams/Http/Controllers/TeamSettingsController.php:18
 * @route '/teams/{key}/settings'
 */
index.head = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(args, options),
    method: 'head',
})

    /**
* @see \App\Modules\Teams\Http\Controllers\TeamSettingsController::index
 * @see app/Modules/Teams/Http/Controllers/TeamSettingsController.php:18
 * @route '/teams/{key}/settings'
 */
    const indexForm = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: index.url(args, options),
        method: 'get',
    })

            /**
* @see \App\Modules\Teams\Http\Controllers\TeamSettingsController::index
 * @see app/Modules/Teams/Http/Controllers/TeamSettingsController.php:18
 * @route '/teams/{key}/settings'
 */
        indexForm.get = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: index.url(args, options),
            method: 'get',
        })
            /**
* @see \App\Modules\Teams\Http\Controllers\TeamSettingsController::index
 * @see app/Modules/Teams/Http/Controllers/TeamSettingsController.php:18
 * @route '/teams/{key}/settings'
 */
        indexForm.head = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: index.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    index.form = indexForm
const TeamSettingsController = { index }

export default TeamSettingsController