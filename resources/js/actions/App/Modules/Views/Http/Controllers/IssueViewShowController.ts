import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Views\Http\Controllers\IssueViewShowController::show
 * @see app/Modules/Views/Http/Controllers/IssueViewShowController.php:19
 * @route '/views/{view}'
 */
export const show = (args: { view: string | number } | [view: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})

show.definition = {
    methods: ["get","head"],
    url: '/views/{view}',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Views\Http\Controllers\IssueViewShowController::show
 * @see app/Modules/Views/Http/Controllers/IssueViewShowController.php:19
 * @route '/views/{view}'
 */
show.url = (args: { view: string | number } | [view: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { view: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    view: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        view: args.view,
                }

    return show.definition.url
            .replace('{view}', parsedArgs.view.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Views\Http\Controllers\IssueViewShowController::show
 * @see app/Modules/Views/Http/Controllers/IssueViewShowController.php:19
 * @route '/views/{view}'
 */
show.get = (args: { view: string | number } | [view: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})
/**
* @see \App\Modules\Views\Http\Controllers\IssueViewShowController::show
 * @see app/Modules/Views/Http/Controllers/IssueViewShowController.php:19
 * @route '/views/{view}'
 */
show.head = (args: { view: string | number } | [view: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: show.url(args, options),
    method: 'head',
})

    /**
* @see \App\Modules\Views\Http\Controllers\IssueViewShowController::show
 * @see app/Modules/Views/Http/Controllers/IssueViewShowController.php:19
 * @route '/views/{view}'
 */
    const showForm = (args: { view: string | number } | [view: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: show.url(args, options),
        method: 'get',
    })

            /**
* @see \App\Modules\Views\Http\Controllers\IssueViewShowController::show
 * @see app/Modules/Views/Http/Controllers/IssueViewShowController.php:19
 * @route '/views/{view}'
 */
        showForm.get = (args: { view: string | number } | [view: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url(args, options),
            method: 'get',
        })
            /**
* @see \App\Modules\Views\Http\Controllers\IssueViewShowController::show
 * @see app/Modules/Views/Http/Controllers/IssueViewShowController.php:19
 * @route '/views/{view}'
 */
        showForm.head = (args: { view: string | number } | [view: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    show.form = showForm
const IssueViewShowController = { show }

export default IssueViewShowController