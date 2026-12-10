import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Issues\Http\Controllers\IssueListController::index
 * @see app/Modules/Issues/Http/Controllers/IssueListController.php:20
 * @route '/issues'
 */
export const index = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/issues',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Issues\Http\Controllers\IssueListController::index
 * @see app/Modules/Issues/Http/Controllers/IssueListController.php:20
 * @route '/issues'
 */
index.url = (options?: RouteQueryOptions) => {
    return index.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Issues\Http\Controllers\IssueListController::index
 * @see app/Modules/Issues/Http/Controllers/IssueListController.php:20
 * @route '/issues'
 */
index.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Issues\Http\Controllers\IssueListController::index
 * @see app/Modules/Issues/Http/Controllers/IssueListController.php:20
 * @route '/issues'
 */
index.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Issues\Http\Controllers\IssueListController::index
 * @see app/Modules/Issues/Http/Controllers/IssueListController.php:20
 * @route '/issues'
 */
    const indexForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: index.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Issues\Http\Controllers\IssueListController::index
 * @see app/Modules/Issues/Http/Controllers/IssueListController.php:20
 * @route '/issues'
 */
        indexForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: index.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Issues\Http\Controllers\IssueListController::index
 * @see app/Modules/Issues/Http/Controllers/IssueListController.php:20
 * @route '/issues'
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
const IssueListController = { index }

export default IssueListController