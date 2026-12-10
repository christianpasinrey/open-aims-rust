import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::store
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:32
 * @route '/issues'
 */
export const store = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/issues',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::store
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:32
 * @route '/issues'
 */
store.url = (options?: RouteQueryOptions) => {
    return store.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::store
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:32
 * @route '/issues'
 */
store.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

    /**
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::store
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:32
 * @route '/issues'
 */
    const storeForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: store.url(options),
        method: 'post',
    })

            /**
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::store
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:32
 * @route '/issues'
 */
        storeForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: store.url(options),
            method: 'post',
        })
    
    store.form = storeForm
/**
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::update
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:96
 * @route '/issues/{identifier}'
 */
export const update = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

update.definition = {
    methods: ["patch"],
    url: '/issues/{identifier}',
} satisfies RouteDefinition<["patch"]>

/**
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::update
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:96
 * @route '/issues/{identifier}'
 */
update.url = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { identifier: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    identifier: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        identifier: args.identifier,
                }

    return update.definition.url
            .replace('{identifier}', parsedArgs.identifier.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::update
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:96
 * @route '/issues/{identifier}'
 */
update.patch = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

    /**
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::update
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:96
 * @route '/issues/{identifier}'
 */
    const updateForm = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: update.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'PATCH',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::update
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:96
 * @route '/issues/{identifier}'
 */
        updateForm.patch = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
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
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::archive
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:153
 * @route '/issues/{identifier}/archive'
 */
export const archive = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: archive.url(args, options),
    method: 'post',
})

archive.definition = {
    methods: ["post"],
    url: '/issues/{identifier}/archive',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::archive
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:153
 * @route '/issues/{identifier}/archive'
 */
archive.url = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { identifier: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    identifier: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        identifier: args.identifier,
                }

    return archive.definition.url
            .replace('{identifier}', parsedArgs.identifier.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::archive
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:153
 * @route '/issues/{identifier}/archive'
 */
archive.post = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: archive.url(args, options),
    method: 'post',
})

    /**
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::archive
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:153
 * @route '/issues/{identifier}/archive'
 */
    const archiveForm = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: archive.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::archive
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:153
 * @route '/issues/{identifier}/archive'
 */
        archiveForm.post = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: archive.url(args, options),
            method: 'post',
        })
    
    archive.form = archiveForm
/**
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::unarchive
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:165
 * @route '/issues/{identifier}/unarchive'
 */
export const unarchive = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: unarchive.url(args, options),
    method: 'post',
})

unarchive.definition = {
    methods: ["post"],
    url: '/issues/{identifier}/unarchive',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::unarchive
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:165
 * @route '/issues/{identifier}/unarchive'
 */
unarchive.url = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { identifier: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    identifier: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        identifier: args.identifier,
                }

    return unarchive.definition.url
            .replace('{identifier}', parsedArgs.identifier.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::unarchive
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:165
 * @route '/issues/{identifier}/unarchive'
 */
unarchive.post = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: unarchive.url(args, options),
    method: 'post',
})

    /**
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::unarchive
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:165
 * @route '/issues/{identifier}/unarchive'
 */
    const unarchiveForm = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: unarchive.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::unarchive
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:165
 * @route '/issues/{identifier}/unarchive'
 */
        unarchiveForm.post = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: unarchive.url(args, options),
            method: 'post',
        })
    
    unarchive.form = unarchiveForm
/**
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::destroy
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:175
 * @route '/issues/{identifier}'
 */
export const destroy = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

destroy.definition = {
    methods: ["delete"],
    url: '/issues/{identifier}',
} satisfies RouteDefinition<["delete"]>

/**
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::destroy
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:175
 * @route '/issues/{identifier}'
 */
destroy.url = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { identifier: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    identifier: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        identifier: args.identifier,
                }

    return destroy.definition.url
            .replace('{identifier}', parsedArgs.identifier.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::destroy
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:175
 * @route '/issues/{identifier}'
 */
destroy.delete = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

    /**
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::destroy
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:175
 * @route '/issues/{identifier}'
 */
    const destroyForm = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: destroy.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'DELETE',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Issues\Http\Controllers\IssueWriteController::destroy
 * @see app/Modules/Issues/Http/Controllers/IssueWriteController.php:175
 * @route '/issues/{identifier}'
 */
        destroyForm.delete = (args: { identifier: string | number } | [identifier: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: destroy.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'DELETE',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    destroy.form = destroyForm
const IssueWriteController = { store, update, archive, unarchive, destroy }

export default IssueWriteController