import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../wayfinder'
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::store
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:145
 * @route '/projects/{slug}/milestones'
 */
export const store = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(args, options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/projects/{slug}/milestones',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::store
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:145
 * @route '/projects/{slug}/milestones'
 */
store.url = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return store.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::store
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:145
 * @route '/projects/{slug}/milestones'
 */
store.post = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(args, options),
    method: 'post',
})

    /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::store
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:145
 * @route '/projects/{slug}/milestones'
 */
    const storeForm = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: store.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::store
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:145
 * @route '/projects/{slug}/milestones'
 */
        storeForm.post = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: store.url(args, options),
            method: 'post',
        })
    
    store.form = storeForm
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectMilestoneDetailController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectMilestoneDetailController.php:19
 * @route '/projects/{slug}/milestones/{milestone}'
 */
export const show = (args: { slug: string | number, milestone: string | number } | [slug: string | number, milestone: string | number ], options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})

show.definition = {
    methods: ["get","head"],
    url: '/projects/{slug}/milestones/{milestone}',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectMilestoneDetailController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectMilestoneDetailController.php:19
 * @route '/projects/{slug}/milestones/{milestone}'
 */
show.url = (args: { slug: string | number, milestone: string | number } | [slug: string | number, milestone: string | number ], options?: RouteQueryOptions) => {
    if (Array.isArray(args)) {
        args = {
                    slug: args[0],
                    milestone: args[1],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        slug: args.slug,
                                milestone: args.milestone,
                }

    return show.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace('{milestone}', parsedArgs.milestone.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectMilestoneDetailController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectMilestoneDetailController.php:19
 * @route '/projects/{slug}/milestones/{milestone}'
 */
show.get = (args: { slug: string | number, milestone: string | number } | [slug: string | number, milestone: string | number ], options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectMilestoneDetailController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectMilestoneDetailController.php:19
 * @route '/projects/{slug}/milestones/{milestone}'
 */
show.head = (args: { slug: string | number, milestone: string | number } | [slug: string | number, milestone: string | number ], options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: show.url(args, options),
    method: 'head',
})

    /**
* @see \App\Modules\Projects\Http\Controllers\ProjectMilestoneDetailController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectMilestoneDetailController.php:19
 * @route '/projects/{slug}/milestones/{milestone}'
 */
    const showForm = (args: { slug: string | number, milestone: string | number } | [slug: string | number, milestone: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: show.url(args, options),
        method: 'get',
    })

            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectMilestoneDetailController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectMilestoneDetailController.php:19
 * @route '/projects/{slug}/milestones/{milestone}'
 */
        showForm.get = (args: { slug: string | number, milestone: string | number } | [slug: string | number, milestone: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url(args, options),
            method: 'get',
        })
            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectMilestoneDetailController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectMilestoneDetailController.php:19
 * @route '/projects/{slug}/milestones/{milestone}'
 */
        showForm.head = (args: { slug: string | number, milestone: string | number } | [slug: string | number, milestone: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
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
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::update
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:180
 * @route '/projects/{slug}/milestones/{milestone}'
 */
export const update = (args: { slug: string | number, milestone: string | number } | [slug: string | number, milestone: string | number ], options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

update.definition = {
    methods: ["patch"],
    url: '/projects/{slug}/milestones/{milestone}',
} satisfies RouteDefinition<["patch"]>

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::update
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:180
 * @route '/projects/{slug}/milestones/{milestone}'
 */
update.url = (args: { slug: string | number, milestone: string | number } | [slug: string | number, milestone: string | number ], options?: RouteQueryOptions) => {
    if (Array.isArray(args)) {
        args = {
                    slug: args[0],
                    milestone: args[1],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        slug: args.slug,
                                milestone: args.milestone,
                }

    return update.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace('{milestone}', parsedArgs.milestone.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::update
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:180
 * @route '/projects/{slug}/milestones/{milestone}'
 */
update.patch = (args: { slug: string | number, milestone: string | number } | [slug: string | number, milestone: string | number ], options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

    /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::update
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:180
 * @route '/projects/{slug}/milestones/{milestone}'
 */
    const updateForm = (args: { slug: string | number, milestone: string | number } | [slug: string | number, milestone: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: update.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'PATCH',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::update
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:180
 * @route '/projects/{slug}/milestones/{milestone}'
 */
        updateForm.patch = (args: { slug: string | number, milestone: string | number } | [slug: string | number, milestone: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: update.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'PATCH',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    update.form = updateForm
const milestones = {
    store: Object.assign(store, store),
show: Object.assign(show, show),
update: Object.assign(update, update),
}

export default milestones