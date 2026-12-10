import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Teams\Http\Controllers\TeamListController::index
 * @see app/Modules/Teams/Http/Controllers/TeamListController.php:17
 * @route '/workspace/teams'
 */
export const index = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/workspace/teams',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Teams\Http\Controllers\TeamListController::index
 * @see app/Modules/Teams/Http/Controllers/TeamListController.php:17
 * @route '/workspace/teams'
 */
index.url = (options?: RouteQueryOptions) => {
    return index.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Teams\Http\Controllers\TeamListController::index
 * @see app/Modules/Teams/Http/Controllers/TeamListController.php:17
 * @route '/workspace/teams'
 */
index.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Teams\Http\Controllers\TeamListController::index
 * @see app/Modules/Teams/Http/Controllers/TeamListController.php:17
 * @route '/workspace/teams'
 */
index.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Teams\Http\Controllers\TeamListController::index
 * @see app/Modules/Teams/Http/Controllers/TeamListController.php:17
 * @route '/workspace/teams'
 */
    const indexForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: index.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Teams\Http\Controllers\TeamListController::index
 * @see app/Modules/Teams/Http/Controllers/TeamListController.php:17
 * @route '/workspace/teams'
 */
        indexForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: index.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Teams\Http\Controllers\TeamListController::index
 * @see app/Modules/Teams/Http/Controllers/TeamListController.php:17
 * @route '/workspace/teams'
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
const TeamListController = { index }

export default TeamListController