import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::index
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:24
 * @route '/teams/{key}/labels'
 */
export const index = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(args, options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/teams/{key}/labels',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::index
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:24
 * @route '/teams/{key}/labels'
 */
index.url = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { key: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    key: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        key: args.key,
                }

    return index.definition.url
            .replace('{key}', parsedArgs.key.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::index
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:24
 * @route '/teams/{key}/labels'
 */
index.get = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(args, options),
    method: 'get',
})
/**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::index
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:24
 * @route '/teams/{key}/labels'
 */
index.head = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(args, options),
    method: 'head',
})

    /**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::index
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:24
 * @route '/teams/{key}/labels'
 */
    const indexForm = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: index.url(args, options),
        method: 'get',
    })

            /**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::index
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:24
 * @route '/teams/{key}/labels'
 */
        indexForm.get = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: index.url(args, options),
            method: 'get',
        })
            /**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::index
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:24
 * @route '/teams/{key}/labels'
 */
        indexForm.head = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: index.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    index.form = indexForm
/**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::store
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:51
 * @route '/teams/{key}/labels'
 */
export const store = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(args, options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/teams/{key}/labels',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::store
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:51
 * @route '/teams/{key}/labels'
 */
store.url = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { key: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    key: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        key: args.key,
                }

    return store.definition.url
            .replace('{key}', parsedArgs.key.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::store
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:51
 * @route '/teams/{key}/labels'
 */
store.post = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(args, options),
    method: 'post',
})

    /**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::store
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:51
 * @route '/teams/{key}/labels'
 */
    const storeForm = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: store.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Modules\Teams\Http\Controllers\LabelWriteController::store
 * @see app/Modules/Teams/Http/Controllers/LabelWriteController.php:51
 * @route '/teams/{key}/labels'
 */
        storeForm.post = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: store.url(args, options),
            method: 'post',
        })
    
    store.form = storeForm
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
const LabelWriteController = { index, store, update, destroy }

export default LabelWriteController