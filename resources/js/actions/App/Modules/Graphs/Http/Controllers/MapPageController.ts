import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Graphs\Http\Controllers\MapPageController::show
 * @see app/Modules/Graphs/Http/Controllers/MapPageController.php:22
 * @route '/map'
 */
export const show = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(options),
    method: 'get',
})

show.definition = {
    methods: ["get","head"],
    url: '/map',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Graphs\Http\Controllers\MapPageController::show
 * @see app/Modules/Graphs/Http/Controllers/MapPageController.php:22
 * @route '/map'
 */
show.url = (options?: RouteQueryOptions) => {
    return show.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Graphs\Http\Controllers\MapPageController::show
 * @see app/Modules/Graphs/Http/Controllers/MapPageController.php:22
 * @route '/map'
 */
show.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Graphs\Http\Controllers\MapPageController::show
 * @see app/Modules/Graphs/Http/Controllers/MapPageController.php:22
 * @route '/map'
 */
show.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: show.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Graphs\Http\Controllers\MapPageController::show
 * @see app/Modules/Graphs/Http/Controllers/MapPageController.php:22
 * @route '/map'
 */
    const showForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: show.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Graphs\Http\Controllers\MapPageController::show
 * @see app/Modules/Graphs/Http/Controllers/MapPageController.php:22
 * @route '/map'
 */
        showForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Graphs\Http\Controllers\MapPageController::show
 * @see app/Modules/Graphs/Http/Controllers/MapPageController.php:22
 * @route '/map'
 */
        showForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url({
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    show.form = showForm
const MapPageController = { show }

export default MapPageController