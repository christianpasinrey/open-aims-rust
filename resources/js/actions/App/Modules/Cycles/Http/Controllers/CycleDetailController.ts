import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Cycles\Http\Controllers\CycleDetailController::show
 * @see app/Modules/Cycles/Http/Controllers/CycleDetailController.php:32
 * @route '/cycles/{number}'
 */
export const show = (args: { number: string | number } | [number: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})

show.definition = {
    methods: ["get","head"],
    url: '/cycles/{number}',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Cycles\Http\Controllers\CycleDetailController::show
 * @see app/Modules/Cycles/Http/Controllers/CycleDetailController.php:32
 * @route '/cycles/{number}'
 */
show.url = (args: { number: string | number } | [number: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { number: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    number: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        number: args.number,
                }

    return show.definition.url
            .replace('{number}', parsedArgs.number.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Cycles\Http\Controllers\CycleDetailController::show
 * @see app/Modules/Cycles/Http/Controllers/CycleDetailController.php:32
 * @route '/cycles/{number}'
 */
show.get = (args: { number: string | number } | [number: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})
/**
* @see \App\Modules\Cycles\Http\Controllers\CycleDetailController::show
 * @see app/Modules/Cycles/Http/Controllers/CycleDetailController.php:32
 * @route '/cycles/{number}'
 */
show.head = (args: { number: string | number } | [number: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: show.url(args, options),
    method: 'head',
})

    /**
* @see \App\Modules\Cycles\Http\Controllers\CycleDetailController::show
 * @see app/Modules/Cycles/Http/Controllers/CycleDetailController.php:32
 * @route '/cycles/{number}'
 */
    const showForm = (args: { number: string | number } | [number: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: show.url(args, options),
        method: 'get',
    })

            /**
* @see \App\Modules\Cycles\Http\Controllers\CycleDetailController::show
 * @see app/Modules/Cycles/Http/Controllers/CycleDetailController.php:32
 * @route '/cycles/{number}'
 */
        showForm.get = (args: { number: string | number } | [number: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url(args, options),
            method: 'get',
        })
            /**
* @see \App\Modules\Cycles\Http\Controllers\CycleDetailController::show
 * @see app/Modules/Cycles/Http/Controllers/CycleDetailController.php:32
 * @route '/cycles/{number}'
 */
        showForm.head = (args: { number: string | number } | [number: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    show.form = showForm
const CycleDetailController = { show }

export default CycleDetailController