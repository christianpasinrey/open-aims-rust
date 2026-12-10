import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition } from './../../../wayfinder'
/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceUserSearchController::search
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceUserSearchController.php:17
 * @route '/workspace/users/search'
 */
export const search = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: search.url(options),
    method: 'get',
})

search.definition = {
    methods: ["get","head"],
    url: '/workspace/users/search',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceUserSearchController::search
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceUserSearchController.php:17
 * @route '/workspace/users/search'
 */
search.url = (options?: RouteQueryOptions) => {
    return search.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceUserSearchController::search
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceUserSearchController.php:17
 * @route '/workspace/users/search'
 */
search.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: search.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceUserSearchController::search
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceUserSearchController.php:17
 * @route '/workspace/users/search'
 */
search.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: search.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceUserSearchController::search
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceUserSearchController.php:17
 * @route '/workspace/users/search'
 */
    const searchForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: search.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceUserSearchController::search
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceUserSearchController.php:17
 * @route '/workspace/users/search'
 */
        searchForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: search.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceUserSearchController::search
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceUserSearchController.php:17
 * @route '/workspace/users/search'
 */
        searchForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: search.url({
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    search.form = searchForm
const users = {
    search: Object.assign(search, search),
}

export default users