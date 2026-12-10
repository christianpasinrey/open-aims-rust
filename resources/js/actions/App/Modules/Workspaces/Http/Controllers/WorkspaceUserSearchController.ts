import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceUserSearchController::index
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceUserSearchController.php:17
 * @route '/workspace/users/search'
 */
export const index = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/workspace/users/search',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceUserSearchController::index
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceUserSearchController.php:17
 * @route '/workspace/users/search'
 */
index.url = (options?: RouteQueryOptions) => {
    return index.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceUserSearchController::index
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceUserSearchController.php:17
 * @route '/workspace/users/search'
 */
index.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceUserSearchController::index
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceUserSearchController.php:17
 * @route '/workspace/users/search'
 */
index.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceUserSearchController::index
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceUserSearchController.php:17
 * @route '/workspace/users/search'
 */
    const indexForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: index.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceUserSearchController::index
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceUserSearchController.php:17
 * @route '/workspace/users/search'
 */
        indexForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: index.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceUserSearchController::index
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceUserSearchController.php:17
 * @route '/workspace/users/search'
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
const WorkspaceUserSearchController = { index }

export default WorkspaceUserSearchController