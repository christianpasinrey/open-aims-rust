import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../wayfinder'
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
const inbox = {
    accept: Object.assign(accept, accept),
decline: Object.assign(decline, decline),
}

export default inbox