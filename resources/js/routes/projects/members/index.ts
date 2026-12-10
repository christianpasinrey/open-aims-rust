import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../wayfinder'
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::attach
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:316
 * @route '/projects/{slug}/members'
 */
export const attach = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: attach.url(args, options),
    method: 'post',
})

attach.definition = {
    methods: ["post"],
    url: '/projects/{slug}/members',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::attach
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:316
 * @route '/projects/{slug}/members'
 */
attach.url = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { slug: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    slug: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        slug: args.slug,
                }

    return attach.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::attach
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:316
 * @route '/projects/{slug}/members'
 */
attach.post = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: attach.url(args, options),
    method: 'post',
})

    /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::attach
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:316
 * @route '/projects/{slug}/members'
 */
    const attachForm = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: attach.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::attach
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:316
 * @route '/projects/{slug}/members'
 */
        attachForm.post = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: attach.url(args, options),
            method: 'post',
        })
    
    attach.form = attachForm
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::detach
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:356
 * @route '/projects/{slug}/members/{userId}'
 */
export const detach = (args: { slug: string | number, userId: string | number } | [slug: string | number, userId: string | number ], options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: detach.url(args, options),
    method: 'delete',
})

detach.definition = {
    methods: ["delete"],
    url: '/projects/{slug}/members/{userId}',
} satisfies RouteDefinition<["delete"]>

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::detach
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:356
 * @route '/projects/{slug}/members/{userId}'
 */
detach.url = (args: { slug: string | number, userId: string | number } | [slug: string | number, userId: string | number ], options?: RouteQueryOptions) => {
    if (Array.isArray(args)) {
        args = {
                    slug: args[0],
                    userId: args[1],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        slug: args.slug,
                                userId: args.userId,
                }

    return detach.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace('{userId}', parsedArgs.userId.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::detach
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:356
 * @route '/projects/{slug}/members/{userId}'
 */
detach.delete = (args: { slug: string | number, userId: string | number } | [slug: string | number, userId: string | number ], options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: detach.url(args, options),
    method: 'delete',
})

    /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::detach
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:356
 * @route '/projects/{slug}/members/{userId}'
 */
    const detachForm = (args: { slug: string | number, userId: string | number } | [slug: string | number, userId: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: detach.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'DELETE',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::detach
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:356
 * @route '/projects/{slug}/members/{userId}'
 */
        detachForm.delete = (args: { slug: string | number, userId: string | number } | [slug: string | number, userId: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: detach.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'DELETE',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    detach.form = detachForm
const members = {
    attach: Object.assign(attach, attach),
detach: Object.assign(detach, detach),
}

export default members