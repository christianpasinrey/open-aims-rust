import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Views\Http\Controllers\IssueViewListController::index
 * @see app/Modules/Views/Http/Controllers/IssueViewListController.php:17
 * @route '/views'
 */
export const index = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/views',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Views\Http\Controllers\IssueViewListController::index
 * @see app/Modules/Views/Http/Controllers/IssueViewListController.php:17
 * @route '/views'
 */
index.url = (options?: RouteQueryOptions) => {
    return index.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Views\Http\Controllers\IssueViewListController::index
 * @see app/Modules/Views/Http/Controllers/IssueViewListController.php:17
 * @route '/views'
 */
index.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Views\Http\Controllers\IssueViewListController::index
 * @see app/Modules/Views/Http/Controllers/IssueViewListController.php:17
 * @route '/views'
 */
index.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Views\Http\Controllers\IssueViewListController::index
 * @see app/Modules/Views/Http/Controllers/IssueViewListController.php:17
 * @route '/views'
 */
    const indexForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: index.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Views\Http\Controllers\IssueViewListController::index
 * @see app/Modules/Views/Http/Controllers/IssueViewListController.php:17
 * @route '/views'
 */
        indexForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: index.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Views\Http\Controllers\IssueViewListController::index
 * @see app/Modules/Views/Http/Controllers/IssueViewListController.php:17
 * @route '/views'
 */
        indexForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: index.url({
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    index.form = indexForm
const IssueViewListController = { index }

export default IssueViewListController