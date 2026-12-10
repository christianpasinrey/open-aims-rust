import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Issues\Http\Controllers\IssuePreviewController::show
 * @see app/Modules/Issues/Http/Controllers/IssuePreviewController.php:16
 * @route '/issues/{identifier}/preview'
 */
export const show = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})

show.definition = {
    methods: ["get","head"],
    url: '/issues/{identifier}/preview',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Issues\Http\Controllers\IssuePreviewController::show
 * @see app/Modules/Issues/Http/Controllers/IssuePreviewController.php:16
 * @route '/issues/{identifier}/preview'
 */
show.url = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { identifier: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    identifier: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        identifier: args.identifier,
                }

    return show.definition.url
            .replace('{identifier}', parsedArgs.identifier.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Issues\Http\Controllers\IssuePreviewController::show
 * @see app/Modules/Issues/Http/Controllers/IssuePreviewController.php:16
 * @route '/issues/{identifier}/preview'
 */
show.get = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})
/**
* @see \App\Modules\Issues\Http\Controllers\IssuePreviewController::show
 * @see app/Modules/Issues/Http/Controllers/IssuePreviewController.php:16
 * @route '/issues/{identifier}/preview'
 */
show.head = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: show.url(args, options),
    method: 'head',
})

    /**
* @see \App\Modules\Issues\Http\Controllers\IssuePreviewController::show
 * @see app/Modules/Issues/Http/Controllers/IssuePreviewController.php:16
 * @route '/issues/{identifier}/preview'
 */
    const showForm = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: show.url(args, options),
        method: 'get',
    })

            /**
* @see \App\Modules\Issues\Http\Controllers\IssuePreviewController::show
 * @see app/Modules/Issues/Http/Controllers/IssuePreviewController.php:16
 * @route '/issues/{identifier}/preview'
 */
        showForm.get = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url(args, options),
            method: 'get',
        })
            /**
* @see \App\Modules\Issues\Http\Controllers\IssuePreviewController::show
 * @see app/Modules/Issues/Http/Controllers/IssuePreviewController.php:16
 * @route '/issues/{identifier}/preview'
 */
        showForm.head = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    show.form = showForm
const IssuePreviewController = { show }

export default IssuePreviewController