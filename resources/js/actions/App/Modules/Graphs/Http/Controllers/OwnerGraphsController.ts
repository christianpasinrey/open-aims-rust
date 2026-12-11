import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Graphs\Http\Controllers\OwnerGraphsController::show
 * @see app/Modules/Graphs/Http/Controllers/OwnerGraphsController.php:33
 * @route '/graphs/owners/{type}/{id}'
 */
export const show = (args: { type: string | number, id: string | number } | [type: string | number, id: string | number ], options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})

show.definition = {
    methods: ["get","head"],
    url: '/graphs/owners/{type}/{id}',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Graphs\Http\Controllers\OwnerGraphsController::show
 * @see app/Modules/Graphs/Http/Controllers/OwnerGraphsController.php:33
 * @route '/graphs/owners/{type}/{id}'
 */
show.url = (args: { type: string | number, id: string | number } | [type: string | number, id: string | number ], options?: RouteQueryOptions) => {
    if (Array.isArray(args)) {
        args = {
                    type: args[0],
                    id: args[1],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        type: args.type,
                                id: args.id,
                }

    return show.definition.url
            .replace('{type}', parsedArgs.type.toString())
            .replace('{id}', parsedArgs.id.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Graphs\Http\Controllers\OwnerGraphsController::show
 * @see app/Modules/Graphs/Http/Controllers/OwnerGraphsController.php:33
 * @route '/graphs/owners/{type}/{id}'
 */
show.get = (args: { type: string | number, id: string | number } | [type: string | number, id: string | number ], options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})
/**
* @see \App\Modules\Graphs\Http\Controllers\OwnerGraphsController::show
 * @see app/Modules/Graphs/Http/Controllers/OwnerGraphsController.php:33
 * @route '/graphs/owners/{type}/{id}'
 */
show.head = (args: { type: string | number, id: string | number } | [type: string | number, id: string | number ], options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: show.url(args, options),
    method: 'head',
})

    /**
* @see \App\Modules\Graphs\Http\Controllers\OwnerGraphsController::show
 * @see app/Modules/Graphs/Http/Controllers/OwnerGraphsController.php:33
 * @route '/graphs/owners/{type}/{id}'
 */
    const showForm = (args: { type: string | number, id: string | number } | [type: string | number, id: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: show.url(args, options),
        method: 'get',
    })

            /**
* @see \App\Modules\Graphs\Http\Controllers\OwnerGraphsController::show
 * @see app/Modules/Graphs/Http/Controllers/OwnerGraphsController.php:33
 * @route '/graphs/owners/{type}/{id}'
 */
        showForm.get = (args: { type: string | number, id: string | number } | [type: string | number, id: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url(args, options),
            method: 'get',
        })
            /**
* @see \App\Modules\Graphs\Http\Controllers\OwnerGraphsController::show
 * @see app/Modules/Graphs/Http/Controllers/OwnerGraphsController.php:33
 * @route '/graphs/owners/{type}/{id}'
 */
        showForm.head = (args: { type: string | number, id: string | number } | [type: string | number, id: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    show.form = showForm
const OwnerGraphsController = { show }

export default OwnerGraphsController