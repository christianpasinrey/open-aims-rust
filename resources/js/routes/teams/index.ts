import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../wayfinder'
import labels from './labels'
import members79483b from './members'
/**
* @see \App\Modules\Teams\Http\Controllers\TeamWriteController::store
 * @see app/Modules/Teams/Http/Controllers/TeamWriteController.php:24
 * @route '/teams'
 */
export const store = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/teams',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Teams\Http\Controllers\TeamWriteController::store
 * @see app/Modules/Teams/Http/Controllers/TeamWriteController.php:24
 * @route '/teams'
 */
store.url = (options?: RouteQueryOptions) => {
    return store.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Teams\Http\Controllers\TeamWriteController::store
 * @see app/Modules/Teams/Http/Controllers/TeamWriteController.php:24
 * @route '/teams'
 */
store.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

    /**
* @see \App\Modules\Teams\Http\Controllers\TeamWriteController::store
 * @see app/Modules/Teams/Http/Controllers/TeamWriteController.php:24
 * @route '/teams'
 */
    const storeForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: store.url(options),
        method: 'post',
    })

            /**
* @see \App\Modules\Teams\Http\Controllers\TeamWriteController::store
 * @see app/Modules/Teams/Http/Controllers/TeamWriteController.php:24
 * @route '/teams'
 */
        storeForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: store.url(options),
            method: 'post',
        })
    
    store.form = storeForm
/**
* @see \App\Modules\Teams\Http\Controllers\TeamMemberListController::members
 * @see app/Modules/Teams/Http/Controllers/TeamMemberListController.php:18
 * @route '/teams/{key}/members'
 */
export const members = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: members.url(args, options),
    method: 'get',
})

members.definition = {
    methods: ["get","head"],
    url: '/teams/{key}/members',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Teams\Http\Controllers\TeamMemberListController::members
 * @see app/Modules/Teams/Http/Controllers/TeamMemberListController.php:18
 * @route '/teams/{key}/members'
 */
members.url = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return members.definition.url
            .replace('{key}', parsedArgs.key.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Teams\Http\Controllers\TeamMemberListController::members
 * @see app/Modules/Teams/Http/Controllers/TeamMemberListController.php:18
 * @route '/teams/{key}/members'
 */
members.get = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: members.url(args, options),
    method: 'get',
})
/**
* @see \App\Modules\Teams\Http\Controllers\TeamMemberListController::members
 * @see app/Modules/Teams/Http/Controllers/TeamMemberListController.php:18
 * @route '/teams/{key}/members'
 */
members.head = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: members.url(args, options),
    method: 'head',
})

    /**
* @see \App\Modules\Teams\Http\Controllers\TeamMemberListController::members
 * @see app/Modules/Teams/Http/Controllers/TeamMemberListController.php:18
 * @route '/teams/{key}/members'
 */
    const membersForm = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: members.url(args, options),
        method: 'get',
    })

            /**
* @see \App\Modules\Teams\Http\Controllers\TeamMemberListController::members
 * @see app/Modules/Teams/Http/Controllers/TeamMemberListController.php:18
 * @route '/teams/{key}/members'
 */
        membersForm.get = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: members.url(args, options),
            method: 'get',
        })
            /**
* @see \App\Modules\Teams\Http\Controllers\TeamMemberListController::members
 * @see app/Modules/Teams/Http/Controllers/TeamMemberListController.php:18
 * @route '/teams/{key}/members'
 */
        membersForm.head = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: members.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    members.form = membersForm
/**
* @see \App\Modules\Teams\Http\Controllers\TeamSettingsController::settings
 * @see app/Modules/Teams/Http/Controllers/TeamSettingsController.php:18
 * @route '/teams/{key}/settings'
 */
export const settings = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: settings.url(args, options),
    method: 'get',
})

settings.definition = {
    methods: ["get","head"],
    url: '/teams/{key}/settings',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Teams\Http\Controllers\TeamSettingsController::settings
 * @see app/Modules/Teams/Http/Controllers/TeamSettingsController.php:18
 * @route '/teams/{key}/settings'
 */
settings.url = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return settings.definition.url
            .replace('{key}', parsedArgs.key.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Teams\Http\Controllers\TeamSettingsController::settings
 * @see app/Modules/Teams/Http/Controllers/TeamSettingsController.php:18
 * @route '/teams/{key}/settings'
 */
settings.get = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: settings.url(args, options),
    method: 'get',
})
/**
* @see \App\Modules\Teams\Http\Controllers\TeamSettingsController::settings
 * @see app/Modules/Teams/Http/Controllers/TeamSettingsController.php:18
 * @route '/teams/{key}/settings'
 */
settings.head = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: settings.url(args, options),
    method: 'head',
})

    /**
* @see \App\Modules\Teams\Http\Controllers\TeamSettingsController::settings
 * @see app/Modules/Teams/Http/Controllers/TeamSettingsController.php:18
 * @route '/teams/{key}/settings'
 */
    const settingsForm = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: settings.url(args, options),
        method: 'get',
    })

            /**
* @see \App\Modules\Teams\Http\Controllers\TeamSettingsController::settings
 * @see app/Modules/Teams/Http/Controllers/TeamSettingsController.php:18
 * @route '/teams/{key}/settings'
 */
        settingsForm.get = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: settings.url(args, options),
            method: 'get',
        })
            /**
* @see \App\Modules\Teams\Http\Controllers\TeamSettingsController::settings
 * @see app/Modules/Teams/Http/Controllers/TeamSettingsController.php:18
 * @route '/teams/{key}/settings'
 */
        settingsForm.head = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: settings.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    settings.form = settingsForm
/**
* @see \App\Modules\Teams\Http\Controllers\TeamWriteController::update
 * @see app/Modules/Teams/Http/Controllers/TeamWriteController.php:59
 * @route '/teams/{key}'
 */
export const update = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

update.definition = {
    methods: ["patch"],
    url: '/teams/{key}',
} satisfies RouteDefinition<["patch"]>

/**
* @see \App\Modules\Teams\Http\Controllers\TeamWriteController::update
 * @see app/Modules/Teams/Http/Controllers/TeamWriteController.php:59
 * @route '/teams/{key}'
 */
update.url = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return update.definition.url
            .replace('{key}', parsedArgs.key.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Teams\Http\Controllers\TeamWriteController::update
 * @see app/Modules/Teams/Http/Controllers/TeamWriteController.php:59
 * @route '/teams/{key}'
 */
update.patch = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

    /**
* @see \App\Modules\Teams\Http\Controllers\TeamWriteController::update
 * @see app/Modules/Teams/Http/Controllers/TeamWriteController.php:59
 * @route '/teams/{key}'
 */
    const updateForm = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: update.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'PATCH',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Teams\Http\Controllers\TeamWriteController::update
 * @see app/Modules/Teams/Http/Controllers/TeamWriteController.php:59
 * @route '/teams/{key}'
 */
        updateForm.patch = (args: { key: string | number } | [key: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: update.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'PATCH',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    update.form = updateForm
const teams = {
    store: Object.assign(store, store),
labels: Object.assign(labels, labels),
members: Object.assign(members, members79483b),
settings: Object.assign(settings, settings),
update: Object.assign(update, update),
}

export default teams