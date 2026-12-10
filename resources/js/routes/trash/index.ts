import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition } from './../../wayfinder'
/**
* @see \App\Modules\Projects\Http\Controllers\TrashController::index
 * @see app/Modules/Projects/Http/Controllers/TrashController.php:19
 * @route '/trash'
 */
export const index = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/trash',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Projects\Http\Controllers\TrashController::index
 * @see app/Modules/Projects/Http/Controllers/TrashController.php:19
 * @route '/trash'
 */
index.url = (options?: RouteQueryOptions) => {
    return index.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Projects\Http\Controllers\TrashController::index
 * @see app/Modules/Projects/Http/Controllers/TrashController.php:19
 * @route '/trash'
 */
index.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Projects\Http\Controllers\TrashController::index
 * @see app/Modules/Projects/Http/Controllers/TrashController.php:19
 * @route '/trash'
 */
index.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Projects\Http\Controllers\TrashController::index
 * @see app/Modules/Projects/Http/Controllers/TrashController.php:19
 * @route '/trash'
 */
    const indexForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: index.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Projects\Http\Controllers\TrashController::index
 * @see app/Modules/Projects/Http/Controllers/TrashController.php:19
 * @route '/trash'
 */
        indexForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: index.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Projects\Http\Controllers\TrashController::index
 * @see app/Modules/Projects/Http/Controllers/TrashController.php:19
 * @route '/trash'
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
const trash = {
    index: Object.assign(index, index),
}

export default trash