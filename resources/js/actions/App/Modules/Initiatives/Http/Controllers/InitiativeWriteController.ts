import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::store
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:17
 * @route '/initiatives'
 */
export const store = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/initiatives',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::store
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:17
 * @route '/initiatives'
 */
store.url = (options?: RouteQueryOptions) => {
    return store.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::store
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:17
 * @route '/initiatives'
 */
store.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

    /**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::store
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:17
 * @route '/initiatives'
 */
    const storeForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: store.url(options),
        method: 'post',
    })

            /**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::store
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:17
 * @route '/initiatives'
 */
        storeForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: store.url(options),
            method: 'post',
        })
    
    store.form = storeForm
/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::update
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:66
 * @route '/initiatives/{slug}'
 */
export const update = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

update.definition = {
    methods: ["patch"],
    url: '/initiatives/{slug}',
} satisfies RouteDefinition<["patch"]>

/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::update
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:66
 * @route '/initiatives/{slug}'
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
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::update
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:66
 * @route '/initiatives/{slug}'
 */
update.patch = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

    /**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::update
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:66
 * @route '/initiatives/{slug}'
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
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::update
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:66
 * @route '/initiatives/{slug}'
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
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::attachProject
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:109
 * @route '/initiatives/{slug}/projects'
 */
export const attachProject = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: attachProject.url(args, options),
    method: 'post',
})

attachProject.definition = {
    methods: ["post"],
    url: '/initiatives/{slug}/projects',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::attachProject
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:109
 * @route '/initiatives/{slug}/projects'
 */
attachProject.url = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return attachProject.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::attachProject
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:109
 * @route '/initiatives/{slug}/projects'
 */
attachProject.post = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: attachProject.url(args, options),
    method: 'post',
})

    /**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::attachProject
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:109
 * @route '/initiatives/{slug}/projects'
 */
    const attachProjectForm = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: attachProject.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::attachProject
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:109
 * @route '/initiatives/{slug}/projects'
 */
        attachProjectForm.post = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: attachProject.url(args, options),
            method: 'post',
        })
    
    attachProject.form = attachProjectForm
/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::detachProject
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:138
 * @route '/initiatives/{slug}/projects/{project}'
 */
export const detachProject = (args: { slug: string | number, project: string | number } | [slug: string | number, project: string | number ], options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: detachProject.url(args, options),
    method: 'delete',
})

detachProject.definition = {
    methods: ["delete"],
    url: '/initiatives/{slug}/projects/{project}',
} satisfies RouteDefinition<["delete"]>

/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::detachProject
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:138
 * @route '/initiatives/{slug}/projects/{project}'
 */
detachProject.url = (args: { slug: string | number, project: string | number } | [slug: string | number, project: string | number ], options?: RouteQueryOptions) => {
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

    return detachProject.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace('{project}', parsedArgs.project.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::detachProject
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:138
 * @route '/initiatives/{slug}/projects/{project}'
 */
detachProject.delete = (args: { slug: string | number, project: string | number } | [slug: string | number, project: string | number ], options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: detachProject.url(args, options),
    method: 'delete',
})

    /**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::detachProject
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:138
 * @route '/initiatives/{slug}/projects/{project}'
 */
    const detachProjectForm = (args: { slug: string | number, project: string | number } | [slug: string | number, project: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: detachProject.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'DELETE',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::detachProject
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:138
 * @route '/initiatives/{slug}/projects/{project}'
 */
        detachProjectForm.delete = (args: { slug: string | number, project: string | number } | [slug: string | number, project: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: detachProject.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'DELETE',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    detachProject.form = detachProjectForm
const InitiativeWriteController = { store, update, attachProject, detachProject }

export default InitiativeWriteController