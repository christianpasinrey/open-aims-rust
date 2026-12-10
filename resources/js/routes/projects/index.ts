import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../wayfinder'
import milestones from './milestones'
import members from './members'
import labels from './labels'
import resources from './resources'
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectListController::index
 * @see app/Modules/Projects/Http/Controllers/ProjectListController.php:19
 * @route '/projects'
 */
export const index = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/projects',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectListController::index
 * @see app/Modules/Projects/Http/Controllers/ProjectListController.php:19
 * @route '/projects'
 */
index.url = (options?: RouteQueryOptions) => {
    return index.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectListController::index
 * @see app/Modules/Projects/Http/Controllers/ProjectListController.php:19
 * @route '/projects'
 */
index.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectListController::index
 * @see app/Modules/Projects/Http/Controllers/ProjectListController.php:19
 * @route '/projects'
 */
index.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Projects\Http\Controllers\ProjectListController::index
 * @see app/Modules/Projects/Http/Controllers/ProjectListController.php:19
 * @route '/projects'
 */
    const indexForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: index.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectListController::index
 * @see app/Modules/Projects/Http/Controllers/ProjectListController.php:19
 * @route '/projects'
 */
        indexForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: index.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectListController::index
 * @see app/Modules/Projects/Http/Controllers/ProjectListController.php:19
 * @route '/projects'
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
* @see \App\Modules\Projects\Http\Controllers\ProjectPreviewController::preview
 * @see app/Modules/Projects/Http/Controllers/ProjectPreviewController.php:15
 * @route '/projects/{slug}/preview'
 */
export const preview = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: preview.url(args, options),
    method: 'get',
})

preview.definition = {
    methods: ["get","head"],
    url: '/projects/{slug}/preview',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectPreviewController::preview
 * @see app/Modules/Projects/Http/Controllers/ProjectPreviewController.php:15
 * @route '/projects/{slug}/preview'
 */
preview.url = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return preview.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectPreviewController::preview
 * @see app/Modules/Projects/Http/Controllers/ProjectPreviewController.php:15
 * @route '/projects/{slug}/preview'
 */
preview.get = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: preview.url(args, options),
    method: 'get',
})
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectPreviewController::preview
 * @see app/Modules/Projects/Http/Controllers/ProjectPreviewController.php:15
 * @route '/projects/{slug}/preview'
 */
preview.head = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: preview.url(args, options),
    method: 'head',
})

    /**
* @see \App\Modules\Projects\Http\Controllers\ProjectPreviewController::preview
 * @see app/Modules/Projects/Http/Controllers/ProjectPreviewController.php:15
 * @route '/projects/{slug}/preview'
 */
    const previewForm = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: preview.url(args, options),
        method: 'get',
    })

            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectPreviewController::preview
 * @see app/Modules/Projects/Http/Controllers/ProjectPreviewController.php:15
 * @route '/projects/{slug}/preview'
 */
        previewForm.get = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: preview.url(args, options),
            method: 'get',
        })
            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectPreviewController::preview
 * @see app/Modules/Projects/Http/Controllers/ProjectPreviewController.php:15
 * @route '/projects/{slug}/preview'
 */
        previewForm.head = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: preview.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    preview.form = previewForm
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectDetailController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectDetailController.php:28
 * @route '/projects/{slug}'
 */
export const show = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})

show.definition = {
    methods: ["get","head"],
    url: '/projects/{slug}',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectDetailController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectDetailController.php:28
 * @route '/projects/{slug}'
 */
show.url = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return show.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectDetailController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectDetailController.php:28
 * @route '/projects/{slug}'
 */
show.get = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectDetailController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectDetailController.php:28
 * @route '/projects/{slug}'
 */
show.head = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: show.url(args, options),
    method: 'head',
})

    /**
* @see \App\Modules\Projects\Http\Controllers\ProjectDetailController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectDetailController.php:28
 * @route '/projects/{slug}'
 */
    const showForm = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: show.url(args, options),
        method: 'get',
    })

            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectDetailController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectDetailController.php:28
 * @route '/projects/{slug}'
 */
        showForm.get = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url(args, options),
            method: 'get',
        })
            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectDetailController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectDetailController.php:28
 * @route '/projects/{slug}'
 */
        showForm.head = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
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
const projects = {
    index: Object.assign(index, index),
store: Object.assign(store, store),
preview: Object.assign(preview, preview),
show: Object.assign(show, show),
update: Object.assign(update, update),
destroy: Object.assign(destroy, destroy),
restore: Object.assign(restore, restore),
forceDestroy: Object.assign(forceDestroy, forceDestroy),
milestones: Object.assign(milestones, milestones),
members: Object.assign(members, members),
labels: Object.assign(labels, labels),
resources: Object.assign(resources, resources),
}

export default projects