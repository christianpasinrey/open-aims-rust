import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../wayfinder'
import inbox from './inbox'
/**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationAcceptController::accept
 * @see app/Modules/Workspaces/Http/Controllers/InvitationAcceptController.php:41
 * @route '/invite/{token}'
 */
export const accept = (args: { token: string | number } | [token: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: accept.url(args, options),
    method: 'post',
})

accept.definition = {
    methods: ["post"],
    url: '/invite/{token}',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationAcceptController::accept
 * @see app/Modules/Workspaces/Http/Controllers/InvitationAcceptController.php:41
 * @route '/invite/{token}'
 */
accept.url = (args: { token: string | number } | [token: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { token: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    token: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        token: args.token,
                }

    return accept.definition.url
            .replace('{token}', parsedArgs.token.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationAcceptController::accept
 * @see app/Modules/Workspaces/Http/Controllers/InvitationAcceptController.php:41
 * @route '/invite/{token}'
 */
accept.post = (args: { token: string | number } | [token: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: accept.url(args, options),
    method: 'post',
})

    /**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationAcceptController::accept
 * @see app/Modules/Workspaces/Http/Controllers/InvitationAcceptController.php:41
 * @route '/invite/{token}'
 */
    const acceptForm = (args: { token: string | number } | [token: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: accept.url(args, options),
        method: 'post',
    })

            /**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationAcceptController::accept
 * @see app/Modules/Workspaces/Http/Controllers/InvitationAcceptController.php:41
 * @route '/invite/{token}'
 */
        acceptForm.post = (args: { token: string | number } | [token: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: accept.url(args, options),
            method: 'post',
        })
    
    accept.form = acceptForm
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
const invitations = {
    accept: Object.assign(accept, accept),
pending: Object.assign(pending, pending),
inbox: Object.assign(inbox, inbox),
}

export default invitations