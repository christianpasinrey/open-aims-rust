import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::store
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:38
 * @route '/projects'
 */
export const store = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/projects',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::store
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:38
 * @route '/projects'
 */
store.url = (options?: RouteQueryOptions) => {
    return store.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::store
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:38
 * @route '/projects'
 */
store.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

    /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::store
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:38
 * @route '/projects'
 */
    const storeForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: store.url(options),
        method: 'post',
    })

            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::store
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:38
 * @route '/projects'
 */
        storeForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: store.url(options),
            method: 'post',
        })
    
    store.form = storeForm
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::update
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:105
 * @route '/projects/{slug}'
 */
export const update = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

update.definition = {
    methods: ["patch"],
    url: '/projects/{slug}',
} satisfies RouteDefinition<["patch"]>

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::update
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:105
 * @route '/projects/{slug}'
 */
update.url = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return update.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::update
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:105
 * @route '/projects/{slug}'
 */
update.patch = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

    /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::update
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:105
 * @route '/projects/{slug}'
 */
    const updateForm = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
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
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:105
 * @route '/projects/{slug}'
 */
        updateForm.patch = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: update.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'PATCH',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    update.form = updateForm
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::destroy
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:231
 * @route '/projects/{slug}'
 */
export const destroy = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

destroy.definition = {
    methods: ["delete"],
    url: '/projects/{slug}',
} satisfies RouteDefinition<["delete"]>

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::destroy
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:231
 * @route '/projects/{slug}'
 */
destroy.url = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return destroy.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::destroy
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:231
 * @route '/projects/{slug}'
 */
destroy.delete = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

    /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::destroy
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:231
 * @route '/projects/{slug}'
 */
    const destroyForm = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: destroy.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'DELETE',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::destroy
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:231
 * @route '/projects/{slug}'
 */
        destroyForm.delete = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: destroy.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'DELETE',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    destroy.form = destroyForm
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::restore
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:263
 * @route '/projects/{slug}/restore'
 */
export const restore = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: restore.url(args, options),
    method: 'post',
})

restore.definition = {
    methods: ["post"],
    url: '/projects/{slug}/restore',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::restore
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:263
 * @route '/projects/{slug}/restore'
 */
restore.url = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return restore.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::restore
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:263
 * @route '/projects/{slug}/restore'
 */
restore.post = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: restore.url(args, options),
    method: 'post',
})

    /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::restore
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:263
 * @route '/projects/{slug}/restore'
 */
    const restoreForm = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: restore.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::restore
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:263
 * @route '/projects/{slug}/restore'
 */
        restoreForm.post = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: restore.url(args, options),
            method: 'post',
        })
    
    restore.form = restoreForm
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::forceDestroy
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:305
 * @route '/projects/{slug}/force'
 */
export const forceDestroy = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: forceDestroy.url(args, options),
    method: 'delete',
})

forceDestroy.definition = {
    methods: ["delete"],
    url: '/projects/{slug}/force',
} satisfies RouteDefinition<["delete"]>

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::forceDestroy
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:305
 * @route '/projects/{slug}/force'
 */
forceDestroy.url = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return forceDestroy.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::forceDestroy
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:305
 * @route '/projects/{slug}/force'
 */
forceDestroy.delete = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: forceDestroy.url(args, options),
    method: 'delete',
})

    /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::forceDestroy
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:305
 * @route '/projects/{slug}/force'
 */
    const forceDestroyForm = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: forceDestroy.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'DELETE',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::forceDestroy
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:305
 * @route '/projects/{slug}/force'
 */
        forceDestroyForm.delete = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: forceDestroy.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'DELETE',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    forceDestroy.form = forceDestroyForm
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::storeMilestone
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:145
 * @route '/projects/{slug}/milestones'
 */
export const storeMilestone = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: storeMilestone.url(args, options),
    method: 'post',
})

storeMilestone.definition = {
    methods: ["post"],
    url: '/projects/{slug}/milestones',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::storeMilestone
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:145
 * @route '/projects/{slug}/milestones'
 */
storeMilestone.url = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return storeMilestone.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::storeMilestone
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:145
 * @route '/projects/{slug}/milestones'
 */
storeMilestone.post = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: storeMilestone.url(args, options),
    method: 'post',
})

    /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::storeMilestone
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:145
 * @route '/projects/{slug}/milestones'
 */
    const storeMilestoneForm = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: storeMilestone.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::storeMilestone
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:145
 * @route '/projects/{slug}/milestones'
 */
        storeMilestoneForm.post = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: storeMilestone.url(args, options),
            method: 'post',
        })
    
    storeMilestone.form = storeMilestoneForm
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::updateMilestone
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:180
 * @route '/projects/{slug}/milestones/{milestone}'
 */
export const updateMilestone = (args: { slug: string | number, milestone: string | number } | [slug: string | number, milestone: string | number ], options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: updateMilestone.url(args, options),
    method: 'patch',
})

updateMilestone.definition = {
    methods: ["patch"],
    url: '/projects/{slug}/milestones/{milestone}',
} satisfies RouteDefinition<["patch"]>

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::updateMilestone
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:180
 * @route '/projects/{slug}/milestones/{milestone}'
 */
updateMilestone.url = (args: { slug: string | number, milestone: string | number } | [slug: string | number, milestone: string | number ], options?: RouteQueryOptions) => {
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

    return updateMilestone.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace('{milestone}', parsedArgs.milestone.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::updateMilestone
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:180
 * @route '/projects/{slug}/milestones/{milestone}'
 */
updateMilestone.patch = (args: { slug: string | number, milestone: string | number } | [slug: string | number, milestone: string | number ], options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: updateMilestone.url(args, options),
    method: 'patch',
})

    /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::updateMilestone
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:180
 * @route '/projects/{slug}/milestones/{milestone}'
 */
    const updateMilestoneForm = (args: { slug: string | number, milestone: string | number } | [slug: string | number, milestone: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: updateMilestone.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'PATCH',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::updateMilestone
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:180
 * @route '/projects/{slug}/milestones/{milestone}'
 */
        updateMilestoneForm.patch = (args: { slug: string | number, milestone: string | number } | [slug: string | number, milestone: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: updateMilestone.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'PATCH',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    updateMilestone.form = updateMilestoneForm
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::attachMember
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:316
 * @route '/projects/{slug}/members'
 */
export const attachMember = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: attachMember.url(args, options),
    method: 'post',
})

attachMember.definition = {
    methods: ["post"],
    url: '/projects/{slug}/members',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::attachMember
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:316
 * @route '/projects/{slug}/members'
 */
attachMember.url = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return attachMember.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::attachMember
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:316
 * @route '/projects/{slug}/members'
 */
attachMember.post = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: attachMember.url(args, options),
    method: 'post',
})

    /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::attachMember
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:316
 * @route '/projects/{slug}/members'
 */
    const attachMemberForm = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: attachMember.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::attachMember
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:316
 * @route '/projects/{slug}/members'
 */
        attachMemberForm.post = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: attachMember.url(args, options),
            method: 'post',
        })
    
    attachMember.form = attachMemberForm
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::detachMember
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:356
 * @route '/projects/{slug}/members/{userId}'
 */
export const detachMember = (args: { slug: string | number, userId: string | number } | [slug: string | number, userId: string | number ], options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: detachMember.url(args, options),
    method: 'delete',
})

detachMember.definition = {
    methods: ["delete"],
    url: '/projects/{slug}/members/{userId}',
} satisfies RouteDefinition<["delete"]>

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::detachMember
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:356
 * @route '/projects/{slug}/members/{userId}'
 */
detachMember.url = (args: { slug: string | number, userId: string | number } | [slug: string | number, userId: string | number ], options?: RouteQueryOptions) => {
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

    return detachMember.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace('{userId}', parsedArgs.userId.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::detachMember
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:356
 * @route '/projects/{slug}/members/{userId}'
 */
detachMember.delete = (args: { slug: string | number, userId: string | number } | [slug: string | number, userId: string | number ], options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: detachMember.url(args, options),
    method: 'delete',
})

    /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::detachMember
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:356
 * @route '/projects/{slug}/members/{userId}'
 */
    const detachMemberForm = (args: { slug: string | number, userId: string | number } | [slug: string | number, userId: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: detachMember.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'DELETE',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::detachMember
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:356
 * @route '/projects/{slug}/members/{userId}'
 */
        detachMemberForm.delete = (args: { slug: string | number, userId: string | number } | [slug: string | number, userId: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: detachMember.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'DELETE',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    detachMember.form = detachMemberForm
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::attachLabel
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:386
 * @route '/projects/{slug}/labels'
 */
export const attachLabel = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: attachLabel.url(args, options),
    method: 'post',
})

attachLabel.definition = {
    methods: ["post"],
    url: '/projects/{slug}/labels',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::attachLabel
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:386
 * @route '/projects/{slug}/labels'
 */
attachLabel.url = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return attachLabel.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::attachLabel
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:386
 * @route '/projects/{slug}/labels'
 */
attachLabel.post = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: attachLabel.url(args, options),
    method: 'post',
})

    /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::attachLabel
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:386
 * @route '/projects/{slug}/labels'
 */
    const attachLabelForm = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: attachLabel.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::attachLabel
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:386
 * @route '/projects/{slug}/labels'
 */
        attachLabelForm.post = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: attachLabel.url(args, options),
            method: 'post',
        })
    
    attachLabel.form = attachLabelForm
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::detachLabel
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:424
 * @route '/projects/{slug}/labels/{labelId}'
 */
export const detachLabel = (args: { slug: string | number, labelId: string | number } | [slug: string | number, labelId: string | number ], options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: detachLabel.url(args, options),
    method: 'delete',
})

detachLabel.definition = {
    methods: ["delete"],
    url: '/projects/{slug}/labels/{labelId}',
} satisfies RouteDefinition<["delete"]>

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::detachLabel
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:424
 * @route '/projects/{slug}/labels/{labelId}'
 */
detachLabel.url = (args: { slug: string | number, labelId: string | number } | [slug: string | number, labelId: string | number ], options?: RouteQueryOptions) => {
    if (Array.isArray(args)) {
        args = {
                    slug: args[0],
                    labelId: args[1],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        slug: args.slug,
                                labelId: args.labelId,
                }

    return detachLabel.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace('{labelId}', parsedArgs.labelId.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::detachLabel
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:424
 * @route '/projects/{slug}/labels/{labelId}'
 */
detachLabel.delete = (args: { slug: string | number, labelId: string | number } | [slug: string | number, labelId: string | number ], options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: detachLabel.url(args, options),
    method: 'delete',
})

    /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::detachLabel
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:424
 * @route '/projects/{slug}/labels/{labelId}'
 */
    const detachLabelForm = (args: { slug: string | number, labelId: string | number } | [slug: string | number, labelId: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: detachLabel.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'DELETE',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectWriteController::detachLabel
 * @see app/Modules/Projects/Http/Controllers/ProjectWriteController.php:424
 * @route '/projects/{slug}/labels/{labelId}'
 */
        detachLabelForm.delete = (args: { slug: string | number, labelId: string | number } | [slug: string | number, labelId: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: detachLabel.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'DELETE',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    detachLabel.form = detachLabelForm
const ProjectWriteController = { store, update, destroy, restore, forceDestroy, storeMilestone, updateMilestone, attachMember, detachMember, attachLabel, detachLabel }

export default ProjectWriteController