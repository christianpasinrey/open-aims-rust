import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Cycles\Http\Controllers\CycleListController::index
 * @see app/Modules/Cycles/Http/Controllers/CycleListController.php:21
 * @route '/cycles'
 */
export const index = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/cycles',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Cycles\Http\Controllers\CycleListController::index
 * @see app/Modules/Cycles/Http/Controllers/CycleListController.php:21
 * @route '/cycles'
 */
index.url = (options?: RouteQueryOptions) => {
    return index.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Cycles\Http\Controllers\CycleListController::index
 * @see app/Modules/Cycles/Http/Controllers/CycleListController.php:21
 * @route '/cycles'
 */
index.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Cycles\Http\Controllers\CycleListController::index
 * @see app/Modules/Cycles/Http/Controllers/CycleListController.php:21
 * @route '/cycles'
 */
index.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Cycles\Http\Controllers\CycleListController::index
 * @see app/Modules/Cycles/Http/Controllers/CycleListController.php:21
 * @route '/cycles'
 */
    const indexForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: index.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Cycles\Http\Controllers\CycleListController::index
 * @see app/Modules/Cycles/Http/Controllers/CycleListController.php:21
 * @route '/cycles'
 */
        indexForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: index.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Cycles\Http\Controllers\CycleListController::index
 * @see app/Modules/Cycles/Http/Controllers/CycleListController.php:21
 * @route '/cycles'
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
const CycleListController = { index }

export default CycleListController