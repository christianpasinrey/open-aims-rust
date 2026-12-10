import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../wayfinder'
/**
* @see \App\Http\Controllers\PlanRawController::__invoke
 * @see app/Http/Controllers/PlanRawController.php:14
 * @route '/plans/{plan}/raw'
 */
export const raw = (args: { plan: string | number | { id: string | number } } | [plan: string | number | { id: string | number } ] | string | number | { id: string | number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: raw.url(args, options),
    method: 'get',
})

raw.definition = {
    methods: ["get","head"],
    url: '/plans/{plan}/raw',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Http\Controllers\PlanRawController::__invoke
 * @see app/Http/Controllers/PlanRawController.php:14
 * @route '/plans/{plan}/raw'
 */
raw.url = (args: { plan: string | number | { id: string | number } } | [plan: string | number | { id: string | number } ] | string | number | { id: string | number }, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { plan: args }
    }

            if (typeof args === 'object' && !Array.isArray(args) && 'id' in args) {
            args = { plan: args.id }
        }
    
    if (Array.isArray(args)) {
        args = {
                    plan: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        plan: typeof args.plan === 'object'
                ? args.plan.id
                : args.plan,
                }

    return raw.definition.url
            .replace('{plan}', parsedArgs.plan.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\PlanRawController::__invoke
 * @see app/Http/Controllers/PlanRawController.php:14
 * @route '/plans/{plan}/raw'
 */
raw.get = (args: { plan: string | number | { id: string | number } } | [plan: string | number | { id: string | number } ] | string | number | { id: string | number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: raw.url(args, options),
    method: 'get',
})
/**
* @see \App\Http\Controllers\PlanRawController::__invoke
 * @see app/Http/Controllers/PlanRawController.php:14
 * @route '/plans/{plan}/raw'
 */
raw.head = (args: { plan: string | number | { id: string | number } } | [plan: string | number | { id: string | number } ] | string | number | { id: string | number }, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: raw.url(args, options),
    method: 'head',
})

    /**
* @see \App\Http\Controllers\PlanRawController::__invoke
 * @see app/Http/Controllers/PlanRawController.php:14
 * @route '/plans/{plan}/raw'
 */
    const rawForm = (args: { plan: string | number | { id: string | number } } | [plan: string | number | { id: string | number } ] | string | number | { id: string | number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: raw.url(args, options),
        method: 'get',
    })

            /**
* @see \App\Http\Controllers\PlanRawController::__invoke
 * @see app/Http/Controllers/PlanRawController.php:14
 * @route '/plans/{plan}/raw'
 */
        rawForm.get = (args: { plan: string | number | { id: string | number } } | [plan: string | number | { id: string | number } ] | string | number | { id: string | number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: raw.url(args, options),
            method: 'get',
        })
            /**
* @see \App\Http\Controllers\PlanRawController::__invoke
 * @see app/Http/Controllers/PlanRawController.php:14
 * @route '/plans/{plan}/raw'
 */
        rawForm.head = (args: { plan: string | number | { id: string | number } } | [plan: string | number | { id: string | number } ] | string | number | { id: string | number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: raw.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    raw.form = rawForm
const plans = {
    raw: Object.assign(raw, raw),
}

export default plans