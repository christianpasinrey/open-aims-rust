import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationInboxController::pending
 * @see app/Modules/Workspaces/Http/Controllers/InvitationInboxController.php:17
 * @route '/invitations/pending'
 */
export const pending = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: pending.url(options),
    method: 'get',
})

pending.definition = {
    methods: ["get","head"],
    url: '/invitations/pending',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationInboxController::pending
 * @see app/Modules/Workspaces/Http/Controllers/InvitationInboxController.php:17
 * @route '/invitations/pending'
 */
pending.url = (options?: RouteQueryOptions) => {
    return pending.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationInboxController::pending
 * @see app/Modules/Workspaces/Http/Controllers/InvitationInboxController.php:17
 * @route '/invitations/pending'
 */
pending.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: pending.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationInboxController::pending
 * @see app/Modules/Workspaces/Http/Controllers/InvitationInboxController.php:17
 * @route '/invitations/pending'
 */
pending.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: pending.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationInboxController::pending
 * @see app/Modules/Workspaces/Http/Controllers/InvitationInboxController.php:17
 * @route '/invitations/pending'
 */
    const pendingForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: pending.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationInboxController::pending
 * @see app/Modules/Workspaces/Http/Controllers/InvitationInboxController.php:17
 * @route '/invitations/pending'
 */
        pendingForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: pending.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationInboxController::pending
 * @see app/Modules/Workspaces/Http/Controllers/InvitationInboxController.php:17
 * @route '/invitations/pending'
 */
        pendingForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: pending.url({
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    pending.form = pendingForm
/**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationInboxController::accept
 * @see app/Modules/Workspaces/Http/Controllers/InvitationInboxController.php:43
 * @route '/invitations/{id}/accept'
 */
export const accept = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: accept.url(args, options),
    method: 'post',
})

accept.definition = {
    methods: ["post"],
    url: '/invitations/{id}/accept',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationInboxController::accept
 * @see app/Modules/Workspaces/Http/Controllers/InvitationInboxController.php:43
 * @route '/invitations/{id}/accept'
 */
accept.url = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return accept.definition.url
            .replace('{id}', parsedArgs.id.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationInboxController::accept
 * @see app/Modules/Workspaces/Http/Controllers/InvitationInboxController.php:43
 * @route '/invitations/{id}/accept'
 */
accept.post = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: accept.url(args, options),
    method: 'post',
})

    /**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationInboxController::accept
 * @see app/Modules/Workspaces/Http/Controllers/InvitationInboxController.php:43
 * @route '/invitations/{id}/accept'
 */
    const acceptForm = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: accept.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationInboxController::accept
 * @see app/Modules/Workspaces/Http/Controllers/InvitationInboxController.php:43
 * @route '/invitations/{id}/accept'
 */
        acceptForm.post = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: accept.url(args, options),
            method: 'post',
        })
    
    accept.form = acceptForm
/**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationInboxController::decline
 * @see app/Modules/Workspaces/Http/Controllers/InvitationInboxController.php:56
 * @route '/invitations/{id}/decline'
 */
export const decline = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: decline.url(args, options),
    method: 'post',
})

decline.definition = {
    methods: ["post"],
    url: '/invitations/{id}/decline',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationInboxController::decline
 * @see app/Modules/Workspaces/Http/Controllers/InvitationInboxController.php:56
 * @route '/invitations/{id}/decline'
 */
decline.url = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return decline.definition.url
            .replace('{id}', parsedArgs.id.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationInboxController::decline
 * @see app/Modules/Workspaces/Http/Controllers/InvitationInboxController.php:56
 * @route '/invitations/{id}/decline'
 */
decline.post = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: decline.url(args, options),
    method: 'post',
})

    /**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationInboxController::decline
 * @see app/Modules/Workspaces/Http/Controllers/InvitationInboxController.php:56
 * @route '/invitations/{id}/decline'
 */
    const declineForm = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: decline.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationInboxController::decline
 * @see app/Modules/Workspaces/Http/Controllers/InvitationInboxController.php:56
 * @route '/invitations/{id}/decline'
 */
        declineForm.post = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: decline.url(args, options),
            method: 'post',
        })
    
    decline.form = declineForm
const InvitationInboxController = { pending, accept, decline }

export default InvitationInboxController