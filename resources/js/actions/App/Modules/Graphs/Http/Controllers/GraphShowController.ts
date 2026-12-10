import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Graphs\Http\Controllers\GraphShowController::show
 * @see app/Modules/Graphs/Http/Controllers/GraphShowController.php:16
 * @route '/graphs/{graph}'
 */
export const show = (args: { graph: string | number } | [graph: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})

show.definition = {
    methods: ["get","head"],
    url: '/graphs/{graph}',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Graphs\Http\Controllers\GraphShowController::show
 * @see app/Modules/Graphs/Http/Controllers/GraphShowController.php:16
 * @route '/graphs/{graph}'
 */
show.url = (args: { graph: string | number } | [graph: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { graph: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    graph: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        graph: args.graph,
                }

    return show.definition.url
            .replace('{graph}', parsedArgs.graph.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Graphs\Http\Controllers\GraphShowController::show
 * @see app/Modules/Graphs/Http/Controllers/GraphShowController.php:16
 * @route '/graphs/{graph}'
 */
show.get = (args: { graph: string | number } | [graph: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})
/**
* @see \App\Modules\Graphs\Http\Controllers\GraphShowController::show
 * @see app/Modules/Graphs/Http/Controllers/GraphShowController.php:16
 * @route '/graphs/{graph}'
 */
show.head = (args: { graph: string | number } | [graph: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: show.url(args, options),
    method: 'head',
})

    /**
* @see \App\Modules\Graphs\Http\Controllers\GraphShowController::show
 * @see app/Modules/Graphs/Http/Controllers/GraphShowController.php:16
 * @route '/graphs/{graph}'
 */
    const showForm = (args: { graph: string | number } | [graph: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: show.url(args, options),
        method: 'get',
    })

            /**
* @see \App\Modules\Graphs\Http\Controllers\GraphShowController::show
 * @see app/Modules/Graphs/Http/Controllers/GraphShowController.php:16
 * @route '/graphs/{graph}'
 */
        showForm.get = (args: { graph: string | number } | [graph: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url(args, options),
            method: 'get',
        })
            /**
* @see \App\Modules\Graphs\Http\Controllers\GraphShowController::show
 * @see app/Modules/Graphs/Http/Controllers/GraphShowController.php:16
 * @route '/graphs/{graph}'
 */
        showForm.head = (args: { graph: string | number } | [graph: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    show.form = showForm
const GraphShowController = { show }

export default GraphShowController