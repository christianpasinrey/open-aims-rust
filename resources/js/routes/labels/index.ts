import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../wayfinder'
/**
* @see \App\Modules\Teams\Http\Controllers\LabelPreviewController::preview
 * @see app/Modules/Teams/Http/Controllers/LabelPreviewController.php:15
 * @route '/labels/{id}/preview'
 */
export const preview = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: preview.url(args, options),
    method: 'get',
})

preview.definition = {
    methods: ["get","head"],
    url: '/labels/{id}/preview',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Teams\Http\Controllers\LabelPreviewController::preview
 * @see app/Modules/Teams/Http/Controllers/LabelPreviewController.php:15
 * @route '/labels/{id}/preview'
 */
preview.url = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { id: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    id: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        id: args.id,
                }

    return preview.definition.url
            .replace('{id}', parsedArgs.id.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Teams\Http\Controllers\LabelPreviewController::preview
 * @see app/Modules/Teams/Http/Controllers/LabelPreviewController.php:15
 * @route '/labels/{id}/preview'
 */
preview.get = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: preview.url(args, options),
    method: 'get',
})
/**
* @see \App\Modules\Teams\Http\Controllers\LabelPreviewController::preview
 * @see app/Modules/Teams/Http/Controllers/LabelPreviewController.php:15
 * @route '/labels/{id}/preview'
 */
preview.head = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: preview.url(args, options),
    method: 'head',
})

    /**
* @see \App\Modules\Teams\Http\Controllers\LabelPreviewController::preview
 * @see app/Modules/Teams/Http/Controllers/LabelPreviewController.php:15
 * @route '/labels/{id}/preview'
 */
    const previewForm = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: preview.url(args, options),
        method: 'get',
    })

            /**
* @see \App\Modules\Teams\Http\Controllers\LabelPreviewController::preview
 * @see app/Modules/Teams/Http/Controllers/LabelPreviewController.php:15
 * @route '/labels/{id}/preview'
 */
        previewForm.get = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: preview.url(args, options),
            method: 'get',
        })
            /**
* @see \App\Modules\Teams\Http\Controllers\LabelPreviewController::preview
 * @see app/Modules/Teams/Http/Controllers/LabelPreviewController.php:15
 * @route '/labels/{id}/preview'
 */
        previewForm.head = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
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
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::update
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:85
 * @route '/labels/{id}'
 */
export const update = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

update.definition = {
    methods: ["patch"],
    url: '/labels/{id}',
} satisfies RouteDefinition<["patch"]>

/**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::update
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:85
 * @route '/labels/{id}'
 */
update.url = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { id: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    id: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        id: args.id,
                }

    return update.definition.url
            .replace('{id}', parsedArgs.id.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::update
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:85
 * @route '/labels/{id}'
 */
update.patch = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

    /**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::update
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:85
 * @route '/labels/{id}'
 */
    const updateForm = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: update.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'PATCH',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::update
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:85
 * @route '/labels/{id}'
 */
        updateForm.patch = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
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
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::destroy
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:100
 * @route '/labels/{id}'
 */
export const destroy = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

destroy.definition = {
    methods: ["delete"],
    url: '/labels/{id}',
} satisfies RouteDefinition<["delete"]>

/**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::destroy
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:100
 * @route '/labels/{id}'
 */
destroy.url = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { id: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    id: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        id: args.id,
                }

    return destroy.definition.url
            .replace('{id}', parsedArgs.id.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::destroy
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:100
 * @route '/labels/{id}'
 */
destroy.delete = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

    /**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::destroy
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:100
 * @route '/labels/{id}'
 */
    const destroyForm = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: destroy.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'DELETE',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::destroy
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:100
 * @route '/labels/{id}'
 */
        destroyForm.delete = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: destroy.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'DELETE',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    destroy.form = destroyForm
const labels = {
    preview: Object.assign(preview, preview),
update: Object.assign(update, update),
destroy: Object.assign(destroy, destroy),
}

export default labels