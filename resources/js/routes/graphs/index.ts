import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../wayfinder'
/**
* @see \App\Modules\Graphs\Http\Controllers\OwnerGraphsController::owner
 * @see app/Modules/Graphs/Http/Controllers/OwnerGraphsController.php:33
 * @route '/graphs/owners/{type}/{id}'
 */
export const owner = (args: { type: string | number, id: string | number } | [type: string | number, id: string | number ], options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: owner.url(args, options),
    method: 'get',
})

owner.definition = {
    methods: ["get","head"],
    url: '/graphs/owners/{type}/{id}',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Graphs\Http\Controllers\OwnerGraphsController::owner
 * @see app/Modules/Graphs/Http/Controllers/OwnerGraphsController.php:33
 * @route '/graphs/owners/{type}/{id}'
 */
owner.url = (args: { type: string | number, id: string | number } | [type: string | number, id: string | number ], options?: RouteQueryOptions) => {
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

    return owner.definition.url
            .replace('{type}', parsedArgs.type.toString())
            .replace('{id}', parsedArgs.id.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Graphs\Http\Controllers\OwnerGraphsController::owner
 * @see app/Modules/Graphs/Http/Controllers/OwnerGraphsController.php:33
 * @route '/graphs/owners/{type}/{id}'
 */
owner.get = (args: { type: string | number, id: string | number } | [type: string | number, id: string | number ], options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: owner.url(args, options),
    method: 'get',
})
/**
* @see \App\Modules\Graphs\Http\Controllers\OwnerGraphsController::owner
 * @see app/Modules/Graphs/Http/Controllers/OwnerGraphsController.php:33
 * @route '/graphs/owners/{type}/{id}'
 */
owner.head = (args: { type: string | number, id: string | number } | [type: string | number, id: string | number ], options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: owner.url(args, options),
    method: 'head',
})

    /**
* @see \App\Modules\Graphs\Http\Controllers\OwnerGraphsController::owner
 * @see app/Modules/Graphs/Http/Controllers/OwnerGraphsController.php:33
 * @route '/graphs/owners/{type}/{id}'
 */
    const ownerForm = (args: { type: string | number, id: string | number } | [type: string | number, id: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: owner.url(args, options),
        method: 'get',
    })

            /**
* @see \App\Modules\Graphs\Http\Controllers\OwnerGraphsController::owner
 * @see app/Modules/Graphs/Http/Controllers/OwnerGraphsController.php:33
 * @route '/graphs/owners/{type}/{id}'
 */
        ownerForm.get = (args: { type: string | number, id: string | number } | [type: string | number, id: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: owner.url(args, options),
            method: 'get',
        })
            /**
* @see \App\Modules\Graphs\Http\Controllers\OwnerGraphsController::owner
 * @see app/Modules/Graphs/Http/Controllers/OwnerGraphsController.php:33
 * @route '/graphs/owners/{type}/{id}'
 */
        ownerForm.head = (args: { type: string | number, id: string | number } | [type: string | number, id: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: owner.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    owner.form = ownerForm
/**
* @see \App\Modules\Graphs\Http\Controllers\GraphMapController::map
 * @see app/Modules/Graphs/Http/Controllers/GraphMapController.php:24
 * @route '/graphs/map'
 */
export const map = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: map.url(options),
    method: 'get',
})

map.definition = {
    methods: ["get","head"],
    url: '/graphs/map',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Graphs\Http\Controllers\GraphMapController::map
 * @see app/Modules/Graphs/Http/Controllers/GraphMapController.php:24
 * @route '/graphs/map'
 */
map.url = (options?: RouteQueryOptions) => {
    return map.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Graphs\Http\Controllers\GraphMapController::map
 * @see app/Modules/Graphs/Http/Controllers/GraphMapController.php:24
 * @route '/graphs/map'
 */
map.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: map.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Graphs\Http\Controllers\GraphMapController::map
 * @see app/Modules/Graphs/Http/Controllers/GraphMapController.php:24
 * @route '/graphs/map'
 */
map.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: map.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Graphs\Http\Controllers\GraphMapController::map
 * @see app/Modules/Graphs/Http/Controllers/GraphMapController.php:24
 * @route '/graphs/map'
 */
    const mapForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: map.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Graphs\Http\Controllers\GraphMapController::map
 * @see app/Modules/Graphs/Http/Controllers/GraphMapController.php:24
 * @route '/graphs/map'
 */
        mapForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: map.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Graphs\Http\Controllers\GraphMapController::map
 * @see app/Modules/Graphs/Http/Controllers/GraphMapController.php:24
 * @route '/graphs/map'
 */
        mapForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: map.url({
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    map.form = mapForm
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
/**
* @see \App\Modules\Graphs\Http\Controllers\GraphImpactController::impact
 * @see app/Modules/Graphs/Http/Controllers/GraphImpactController.php:17
 * @route '/graphs/{graph}/impact'
 */
export const impact = (args: { graph: string | number } | [graph: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: impact.url(args, options),
    method: 'get',
})

impact.definition = {
    methods: ["get","head"],
    url: '/graphs/{graph}/impact',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Graphs\Http\Controllers\GraphImpactController::impact
 * @see app/Modules/Graphs/Http/Controllers/GraphImpactController.php:17
 * @route '/graphs/{graph}/impact'
 */
impact.url = (args: { graph: string | number } | [graph: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return impact.definition.url
            .replace('{graph}', parsedArgs.graph.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Graphs\Http\Controllers\GraphImpactController::impact
 * @see app/Modules/Graphs/Http/Controllers/GraphImpactController.php:17
 * @route '/graphs/{graph}/impact'
 */
impact.get = (args: { graph: string | number } | [graph: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: impact.url(args, options),
    method: 'get',
})
/**
* @see \App\Modules\Graphs\Http\Controllers\GraphImpactController::impact
 * @see app/Modules/Graphs/Http/Controllers/GraphImpactController.php:17
 * @route '/graphs/{graph}/impact'
 */
impact.head = (args: { graph: string | number } | [graph: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: impact.url(args, options),
    method: 'head',
})

    /**
* @see \App\Modules\Graphs\Http\Controllers\GraphImpactController::impact
 * @see app/Modules/Graphs/Http/Controllers/GraphImpactController.php:17
 * @route '/graphs/{graph}/impact'
 */
    const impactForm = (args: { graph: string | number } | [graph: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: impact.url(args, options),
        method: 'get',
    })

            /**
* @see \App\Modules\Graphs\Http\Controllers\GraphImpactController::impact
 * @see app/Modules/Graphs/Http/Controllers/GraphImpactController.php:17
 * @route '/graphs/{graph}/impact'
 */
        impactForm.get = (args: { graph: string | number } | [graph: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: impact.url(args, options),
            method: 'get',
        })
            /**
* @see \App\Modules\Graphs\Http\Controllers\GraphImpactController::impact
 * @see app/Modules/Graphs/Http/Controllers/GraphImpactController.php:17
 * @route '/graphs/{graph}/impact'
 */
        impactForm.head = (args: { graph: string | number } | [graph: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: impact.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    impact.form = impactForm
const graphs = {
    map: Object.assign(map, map),
owner: Object.assign(owner, owner),
show: Object.assign(show, show),
impact: Object.assign(impact, impact),
}

export default graphs