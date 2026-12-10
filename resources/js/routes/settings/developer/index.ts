import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition } from './../../../wayfinder'
import client from './client'
import tokens from './tokens'
/**
* @see \App\Http\Controllers\Settings\DeveloperController::dedupe
 * @see app/Http/Controllers/Settings/DeveloperController.php:170
 * @route '/settings/developer/clients/dedupe'
 */
export const dedupe = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: dedupe.url(options),
    method: 'post',
})

dedupe.definition = {
    methods: ["post"],
    url: '/settings/developer/clients/dedupe',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Http\Controllers\Settings\DeveloperController::dedupe
 * @see app/Http/Controllers/Settings/DeveloperController.php:170
 * @route '/settings/developer/clients/dedupe'
 */
dedupe.url = (options?: RouteQueryOptions) => {
    return dedupe.definition.url + queryParams(options)
}

/**
* @see \App\Http\Controllers\Settings\DeveloperController::dedupe
 * @see app/Http/Controllers/Settings/DeveloperController.php:170
 * @route '/settings/developer/clients/dedupe'
 */
dedupe.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: dedupe.url(options),
    method: 'post',
})

    /**
* @see \App\Http\Controllers\Settings\DeveloperController::dedupe
 * @see app/Http/Controllers/Settings/DeveloperController.php:170
 * @route '/settings/developer/clients/dedupe'
 */
    const dedupeForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: dedupe.url(options),
        method: 'post',
    })

            /**
* @see \App\Http\Controllers\Settings\DeveloperController::dedupe
 * @see app/Http/Controllers/Settings/DeveloperController.php:170
 * @route '/settings/developer/clients/dedupe'
 */
        dedupeForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: dedupe.url(options),
            method: 'post',
        })
    
    dedupe.form = dedupeForm
const developer = {
    dedupe: Object.assign(dedupe, dedupe),
client: Object.assign(client, client),
tokens: Object.assign(tokens, tokens),
}

export default developer