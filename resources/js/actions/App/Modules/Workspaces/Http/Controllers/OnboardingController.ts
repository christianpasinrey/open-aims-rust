import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Workspaces\Http\Controllers\OnboardingController::index
 * @see app/Modules/Workspaces/Http/Controllers/OnboardingController.php:12
 * @route '/onboarding'
 */
export const index = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/onboarding',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Workspaces\Http\Controllers\OnboardingController::index
 * @see app/Modules/Workspaces/Http/Controllers/OnboardingController.php:12
 * @route '/onboarding'
 */
index.url = (options?: RouteQueryOptions) => {
    return index.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Workspaces\Http\Controllers\OnboardingController::index
 * @see app/Modules/Workspaces/Http/Controllers/OnboardingController.php:12
 * @route '/onboarding'
 */
index.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Workspaces\Http\Controllers\OnboardingController::index
 * @see app/Modules/Workspaces/Http/Controllers/OnboardingController.php:12
 * @route '/onboarding'
 */
index.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Workspaces\Http\Controllers\OnboardingController::index
 * @see app/Modules/Workspaces/Http/Controllers/OnboardingController.php:12
 * @route '/onboarding'
 */
    const indexForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: index.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Workspaces\Http\Controllers\OnboardingController::index
 * @see app/Modules/Workspaces/Http/Controllers/OnboardingController.php:12
 * @route '/onboarding'
 */
        indexForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: index.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Workspaces\Http\Controllers\OnboardingController::index
 * @see app/Modules/Workspaces/Http/Controllers/OnboardingController.php:12
 * @route '/onboarding'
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
const OnboardingController = { index }

export default OnboardingController