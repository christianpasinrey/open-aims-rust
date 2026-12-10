import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeListController::index
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeListController.php:18
 * @route '/initiatives'
 */
export const index = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/initiatives',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeListController::index
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeListController.php:18
 * @route '/initiatives'
 */
index.url = (options?: RouteQueryOptions) => {
    return index.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeListController::index
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeListController.php:18
 * @route '/initiatives'
 */
index.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeListController::index
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeListController.php:18
 * @route '/initiatives'
 */
index.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeListController::index
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeListController.php:18
 * @route '/initiatives'
 */
    const indexForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: index.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeListController::index
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeListController.php:18
 * @route '/initiatives'
 */
        indexForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: index.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeListController::index
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeListController.php:18
 * @route '/initiatives'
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
const InitiativeListController = { index }

export default InitiativeListController