import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationWriteController::store
 * @see app/Modules/Workspaces/Http/Controllers/InvitationWriteController.php:19
 * @route '/workspace/invitations'
 */
export const store = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/workspace/invitations',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationWriteController::store
 * @see app/Modules/Workspaces/Http/Controllers/InvitationWriteController.php:19
 * @route '/workspace/invitations'
 */
store.url = (options?: RouteQueryOptions) => {
    return store.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationWriteController::store
 * @see app/Modules/Workspaces/Http/Controllers/InvitationWriteController.php:19
 * @route '/workspace/invitations'
 */
store.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

    /**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationWriteController::store
 * @see app/Modules/Workspaces/Http/Controllers/InvitationWriteController.php:19
 * @route '/workspace/invitations'
 */
    const storeForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: store.url(options),
        method: 'post',
    })

            /**
* @see \App\Modules\Workspaces\Http\Controllers\InvitationWriteController::store
 * @see app/Modules/Workspaces/Http/Controllers/InvitationWriteController.php:19
 * @route '/workspace/invitations'
 */
        storeForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: store.url(options),
            method: 'post',
        })
    
    store.form = storeForm
const InvitationWriteController = { store }

export default InvitationWriteController