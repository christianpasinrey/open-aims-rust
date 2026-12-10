import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../wayfinder'
/**
* @see \App\Modules\Workspaces\Http\Controllers\JoinRequestController::index
 * @see app/Modules/Workspaces/Http/Controllers/JoinRequestController.php:21
 * @route '/workspace/requests'
 */
export const index = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/workspace/requests',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Workspaces\Http\Controllers\JoinRequestController::index
 * @see app/Modules/Workspaces/Http/Controllers/JoinRequestController.php:21
 * @route '/workspace/requests'
 */
index.url = (options?: RouteQueryOptions) => {
    return index.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Workspaces\Http\Controllers\JoinRequestController::index
 * @see app/Modules/Workspaces/Http/Controllers/JoinRequestController.php:21
 * @route '/workspace/requests'
 */
index.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Workspaces\Http\Controllers\JoinRequestController::index
 * @see app/Modules/Workspaces/Http/Controllers/JoinRequestController.php:21
 * @route '/workspace/requests'
 */
index.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Workspaces\Http\Controllers\JoinRequestController::index
 * @see app/Modules/Workspaces/Http/Controllers/JoinRequestController.php:21
 * @route '/workspace/requests'
 */
    const indexForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: index.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Workspaces\Http\Controllers\JoinRequestController::index
 * @see app/Modules/Workspaces/Http/Controllers/JoinRequestController.php:21
 * @route '/workspace/requests'
 */
        indexForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: index.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Workspaces\Http\Controllers\JoinRequestController::index
 * @see app/Modules/Workspaces/Http/Controllers/JoinRequestController.php:21
 * @route '/workspace/requests'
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
* @see \App\Modules\Workspaces\Http\Controllers\JoinRequestController::approve
 * @see app/Modules/Workspaces/Http/Controllers/JoinRequestController.php:52
 * @route '/workspace/requests/{id}/approve'
 */
export const approve = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: approve.url(args, options),
    method: 'post',
})

approve.definition = {
    methods: ["post"],
    url: '/workspace/requests/{id}/approve',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Workspaces\Http\Controllers\JoinRequestController::approve
 * @see app/Modules/Workspaces/Http/Controllers/JoinRequestController.php:52
 * @route '/workspace/requests/{id}/approve'
 */
approve.url = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return approve.definition.url
            .replace('{id}', parsedArgs.id.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Workspaces\Http\Controllers\JoinRequestController::approve
 * @see app/Modules/Workspaces/Http/Controllers/JoinRequestController.php:52
 * @route '/workspace/requests/{id}/approve'
 */
approve.post = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: approve.url(args, options),
    method: 'post',
})

    /**
* @see \App\Modules\Workspaces\Http\Controllers\JoinRequestController::approve
 * @see app/Modules/Workspaces/Http/Controllers/JoinRequestController.php:52
 * @route '/workspace/requests/{id}/approve'
 */
    const approveForm = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: approve.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Modules\Workspaces\Http\Controllers\JoinRequestController::approve
 * @see app/Modules/Workspaces/Http/Controllers/JoinRequestController.php:52
 * @route '/workspace/requests/{id}/approve'
 */
        approveForm.post = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: approve.url(args, options),
            method: 'post',
        })
    
    approve.form = approveForm
/**
* @see \App\Modules\Workspaces\Http\Controllers\JoinRequestController::reject
 * @see app/Modules/Workspaces/Http/Controllers/JoinRequestController.php:57
 * @route '/workspace/requests/{id}/reject'
 */
export const reject = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: reject.url(args, options),
    method: 'post',
})

reject.definition = {
    methods: ["post"],
    url: '/workspace/requests/{id}/reject',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Workspaces\Http\Controllers\JoinRequestController::reject
 * @see app/Modules/Workspaces/Http/Controllers/JoinRequestController.php:57
 * @route '/workspace/requests/{id}/reject'
 */
reject.url = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return reject.definition.url
            .replace('{id}', parsedArgs.id.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Workspaces\Http\Controllers\JoinRequestController::reject
 * @see app/Modules/Workspaces/Http/Controllers/JoinRequestController.php:57
 * @route '/workspace/requests/{id}/reject'
 */
reject.post = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: reject.url(args, options),
    method: 'post',
})

    /**
* @see \App\Modules\Workspaces\Http\Controllers\JoinRequestController::reject
 * @see app/Modules/Workspaces/Http/Controllers/JoinRequestController.php:57
 * @route '/workspace/requests/{id}/reject'
 */
    const rejectForm = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: reject.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Modules\Workspaces\Http\Controllers\JoinRequestController::reject
 * @see app/Modules/Workspaces/Http/Controllers/JoinRequestController.php:57
 * @route '/workspace/requests/{id}/reject'
 */
        rejectForm.post = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: reject.url(args, options),
            method: 'post',
        })
    
    reject.form = rejectForm
const requests = {
    index: Object.assign(index, index),
approve: Object.assign(approve, approve),
reject: Object.assign(reject, reject),
}

export default requests