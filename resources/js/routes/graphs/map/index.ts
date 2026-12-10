import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition } from './../../../wayfinder'
/**
* @see \App\Modules\Graphs\Http\Controllers\MapPageController::page
 * @see app/Modules/Graphs/Http/Controllers/MapPageController.php:22
 * @route '/map'
 */
export const page = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: page.url(options),
    method: 'get',
})

page.definition = {
    methods: ["get","head"],
    url: '/map',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Graphs\Http\Controllers\MapPageController::page
 * @see app/Modules/Graphs/Http/Controllers/MapPageController.php:22
 * @route '/map'
 */
page.url = (options?: RouteQueryOptions) => {
    return page.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Graphs\Http\Controllers\MapPageController::page
 * @see app/Modules/Graphs/Http/Controllers/MapPageController.php:22
 * @route '/map'
 */
page.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: page.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Graphs\Http\Controllers\MapPageController::page
 * @see app/Modules/Graphs/Http/Controllers/MapPageController.php:22
 * @route '/map'
 */
page.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: page.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Graphs\Http\Controllers\MapPageController::page
 * @see app/Modules/Graphs/Http/Controllers/MapPageController.php:22
 * @route '/map'
 */
    const pageForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: page.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Graphs\Http\Controllers\MapPageController::page
 * @see app/Modules/Graphs/Http/Controllers/MapPageController.php:22
 * @route '/map'
 */
        pageForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: page.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Graphs\Http\Controllers\MapPageController::page
 * @see app/Modules/Graphs/Http/Controllers/MapPageController.php:22
 * @route '/map'
 */
        pageForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: page.url({
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    page.form = pageForm