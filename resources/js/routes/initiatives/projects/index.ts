import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../wayfinder'
/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::attach
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:109
 * @route '/initiatives/{slug}/projects'
 */
export const attach = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: attach.url(args, options),
    method: 'post',
})

attach.definition = {
    methods: ["post"],
    url: '/initiatives/{slug}/projects',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::attach
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:109
 * @route '/initiatives/{slug}/projects'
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
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::attach
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:109
 * @route '/initiatives/{slug}/projects'
 */
attach.post = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: attach.url(args, options),
    method: 'post',
})

    /**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::attach
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:109
 * @route '/initiatives/{slug}/projects'
 */
    const attachForm = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: attach.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::attach
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:109
 * @route '/initiatives/{slug}/projects'
 */
        attachForm.post = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: attach.url(args, options),
            method: 'post',
        })
    
    attach.form = attachForm
/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::detach
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:138
 * @route '/initiatives/{slug}/projects/{project}'
 */
export const detach = (args: { slug: string | number, project: string | number } | [slug: string | number, project: string | number ], options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: detach.url(args, options),
    method: 'delete',
})

detach.definition = {
    methods: ["delete"],
    url: '/initiatives/{slug}/projects/{project}',
} satisfies RouteDefinition<["delete"]>

/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::detach
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:138
 * @route '/initiatives/{slug}/projects/{project}'
 */
detach.url = (args: { slug: string | number, project: string | number } | [slug: string | number, project: string | number ], options?: RouteQueryOptions) => {
    if (Array.isArray(args)) {
        args = {
                    slug: args[0],
                    project: args[1],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        slug: args.slug,
                                project: args.project,
                }

    return detach.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace('{project}', parsedArgs.project.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::detach
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:138
 * @route '/initiatives/{slug}/projects/{project}'
 */
detach.delete = (args: { slug: string | number, project: string | number } | [slug: string | number, project: string | number ], options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: detach.url(args, options),
    method: 'delete',
})

    /**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::detach
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:138
 * @route '/initiatives/{slug}/projects/{project}'
 */
    const detachForm = (args: { slug: string | number, project: string | number } | [slug: string | number, project: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: detach.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'DELETE',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::detach
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:138
 * @route '/initiatives/{slug}/projects/{project}'
 */
        detachForm.delete = (args: { slug: string | number, project: string | number } | [slug: string | number, project: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: detach.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'DELETE',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    detach.form = detachForm
const projects = {
    attach: Object.assign(attach, attach),
detach: Object.assign(detach, detach),
}

export default projects