import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition } from './../../../../../../../wayfinder'
/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::webhook
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:97
 * @route '/gh/webhook'
 */
export const webhook = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: webhook.url(options),
    method: 'post',
})

webhook.definition = {
    methods: ["post"],
    url: '/gh/webhook',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::webhook
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:97
 * @route '/gh/webhook'
 */
webhook.url = (options?: RouteQueryOptions) => {
    return webhook.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::webhook
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:97
 * @route '/gh/webhook'
 */
webhook.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: webhook.url(options),
    method: 'post',
})

    /**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::webhook
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:97
 * @route '/gh/webhook'
 */
    const webhookForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: webhook.url(options),
        method: 'post',
    })

            /**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::webhook
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:97
 * @route '/gh/webhook'
 */
        webhookForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: webhook.url(options),
            method: 'post',
        })
    
    webhook.form = webhookForm
/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::install
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:35
 * @route '/gh/install'
 */
export const install = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: install.url(options),
    method: 'get',
})

install.definition = {
    methods: ["get","head"],
    url: '/gh/install',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::install
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:35
 * @route '/gh/install'
 */
install.url = (options?: RouteQueryOptions) => {
    return install.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::install
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:35
 * @route '/gh/install'
 */
install.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: install.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::install
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:35
 * @route '/gh/install'
 */
install.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: install.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::install
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:35
 * @route '/gh/install'
 */
    const installForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: install.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::install
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:35
 * @route '/gh/install'
 */
        installForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: install.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::install
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:35
 * @route '/gh/install'
 */
        installForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: install.url({
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    install.form = installForm
/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::installCallback
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:43
 * @route '/gh/install/callback'
 */
export const installCallback = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: installCallback.url(options),
    method: 'get',
})

installCallback.definition = {
    methods: ["get","head"],
    url: '/gh/install/callback',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::installCallback
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:43
 * @route '/gh/install/callback'
 */
installCallback.url = (options?: RouteQueryOptions) => {
    return installCallback.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::installCallback
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:43
 * @route '/gh/install/callback'
 */
installCallback.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: installCallback.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::installCallback
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:43
 * @route '/gh/install/callback'
 */
installCallback.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: installCallback.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::installCallback
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:43
 * @route '/gh/install/callback'
 */
    const installCallbackForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: installCallback.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::installCallback
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:43
 * @route '/gh/install/callback'
 */
        installCallbackForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: installCallback.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::installCallback
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:43
 * @route '/gh/install/callback'
 */
        installCallbackForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: installCallback.url({
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    installCallback.form = installCallbackForm
/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::sync
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:111
 * @route '/gh/sync'
 */
export const sync = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: sync.url(options),
    method: 'post',
})

sync.definition = {
    methods: ["post"],
    url: '/gh/sync',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::sync
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:111
 * @route '/gh/sync'
 */
sync.url = (options?: RouteQueryOptions) => {
    return sync.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::sync
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:111
 * @route '/gh/sync'
 */
sync.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: sync.url(options),
    method: 'post',
})

    /**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::sync
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:111
 * @route '/gh/sync'
 */
    const syncForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: sync.url(options),
        method: 'post',
    })

            /**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::sync
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:111
 * @route '/gh/sync'
 */
        syncForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: sync.url(options),
            method: 'post',
        })
    
    sync.form = syncForm
/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::reconcile
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:168
 * @route '/gh/reconcile'
 */
export const reconcile = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: reconcile.url(options),
    method: 'post',
})

reconcile.definition = {
    methods: ["post"],
    url: '/gh/reconcile',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::reconcile
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:168
 * @route '/gh/reconcile'
 */
reconcile.url = (options?: RouteQueryOptions) => {
    return reconcile.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::reconcile
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:168
 * @route '/gh/reconcile'
 */
reconcile.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: reconcile.url(options),
    method: 'post',
})

    /**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::reconcile
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:168
 * @route '/gh/reconcile'
 */
    const reconcileForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: reconcile.url(options),
        method: 'post',
    })

            /**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubAppController::reconcile
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubAppController.php:168
 * @route '/gh/reconcile'
 */
        reconcileForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: reconcile.url(options),
            method: 'post',
        })
    
    reconcile.form = reconcileForm
const GithubAppController = { webhook, install, installCallback, sync, reconcile }

export default GithubAppController