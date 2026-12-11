import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceSettingsController::index
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceSettingsController.php:19
 * @route '/workspace/settings'
 */
export const index = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/workspace/settings',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceSettingsController::index
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceSettingsController.php:19
 * @route '/workspace/settings'
 */
index.url = (options?: RouteQueryOptions) => {
    return index.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceSettingsController::index
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceSettingsController.php:19
 * @route '/workspace/settings'
 */
index.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceSettingsController::index
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceSettingsController.php:19
 * @route '/workspace/settings'
 */
index.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceSettingsController::index
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceSettingsController.php:19
 * @route '/workspace/settings'
 */
    const indexForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: index.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceSettingsController::index
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceSettingsController.php:19
 * @route '/workspace/settings'
 */
        indexForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: index.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceSettingsController::index
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceSettingsController.php:19
 * @route '/workspace/settings'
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
const WorkspaceSettingsController = { index }

export default WorkspaceSettingsController