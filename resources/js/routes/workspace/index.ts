import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../wayfinder'
import invitations from './invitations'
import users from './users'
import requests from './requests'
/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubIntegrationSettingsController::github
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubIntegrationSettingsController.php:29
 * @route '/workspace/github'
 */
export const github = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: github.url(options),
    method: 'get',
})

github.definition = {
    methods: ["get","head"],
    url: '/workspace/github',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubIntegrationSettingsController::github
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubIntegrationSettingsController.php:29
 * @route '/workspace/github'
 */
github.url = (options?: RouteQueryOptions) => {
    return github.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubIntegrationSettingsController::github
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubIntegrationSettingsController.php:29
 * @route '/workspace/github'
 */
github.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: github.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubIntegrationSettingsController::github
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubIntegrationSettingsController.php:29
 * @route '/workspace/github'
 */
github.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: github.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubIntegrationSettingsController::github
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubIntegrationSettingsController.php:29
 * @route '/workspace/github'
 */
    const githubForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: github.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubIntegrationSettingsController::github
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubIntegrationSettingsController.php:29
 * @route '/workspace/github'
 */
        githubForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: github.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Integrations\Github\Http\Controllers\GithubIntegrationSettingsController::github
 * @see app/Modules/Integrations/Github/Http/Controllers/GithubIntegrationSettingsController.php:29
 * @route '/workspace/github'
 */
        githubForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: github.url({
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    github.form = githubForm
/**
* @see \App\Modules\Teams\Http\Controllers\TeamListController::teams
 * @see app/Modules/Teams/Http/Controllers/TeamListController.php:17
 * @route '/workspace/teams'
 */
export const teams = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: teams.url(options),
    method: 'get',
})

teams.definition = {
    methods: ["get","head"],
    url: '/workspace/teams',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Teams\Http\Controllers\TeamListController::teams
 * @see app/Modules/Teams/Http/Controllers/TeamListController.php:17
 * @route '/workspace/teams'
 */
teams.url = (options?: RouteQueryOptions) => {
    return teams.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Teams\Http\Controllers\TeamListController::teams
 * @see app/Modules/Teams/Http/Controllers/TeamListController.php:17
 * @route '/workspace/teams'
 */
teams.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: teams.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Teams\Http\Controllers\TeamListController::teams
 * @see app/Modules/Teams/Http/Controllers/TeamListController.php:17
 * @route '/workspace/teams'
 */
teams.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: teams.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Teams\Http\Controllers\TeamListController::teams
 * @see app/Modules/Teams/Http/Controllers/TeamListController.php:17
 * @route '/workspace/teams'
 */
    const teamsForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: teams.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Teams\Http\Controllers\TeamListController::teams
 * @see app/Modules/Teams/Http/Controllers/TeamListController.php:17
 * @route '/workspace/teams'
 */
        teamsForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: teams.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Teams\Http\Controllers\TeamListController::teams
 * @see app/Modules/Teams/Http/Controllers/TeamListController.php:17
 * @route '/workspace/teams'
 */
        teamsForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: teams.url({
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    teams.form = teamsForm
/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceMembersPageController::members
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceMembersPageController.php:28
 * @route '/workspace/members'
 */
export const members = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: members.url(options),
    method: 'get',
})

members.definition = {
    methods: ["get","head"],
    url: '/workspace/members',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceMembersPageController::members
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceMembersPageController.php:28
 * @route '/workspace/members'
 */
members.url = (options?: RouteQueryOptions) => {
    return members.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceMembersPageController::members
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceMembersPageController.php:28
 * @route '/workspace/members'
 */
members.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: members.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceMembersPageController::members
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceMembersPageController.php:28
 * @route '/workspace/members'
 */
members.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: members.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceMembersPageController::members
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceMembersPageController.php:28
 * @route '/workspace/members'
 */
    const membersForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: members.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceMembersPageController::members
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceMembersPageController.php:28
 * @route '/workspace/members'
 */
        membersForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: members.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceMembersPageController::members
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceMembersPageController.php:28
 * @route '/workspace/members'
 */
        membersForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: members.url({
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    members.form = membersForm
/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceSettingsController::settings
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceSettingsController.php:19
 * @route '/workspace/settings'
 */
export const settings = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: settings.url(options),
    method: 'get',
})

settings.definition = {
    methods: ["get","head"],
    url: '/workspace/settings',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceSettingsController::settings
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceSettingsController.php:19
 * @route '/workspace/settings'
 */
settings.url = (options?: RouteQueryOptions) => {
    return settings.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceSettingsController::settings
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceSettingsController.php:19
 * @route '/workspace/settings'
 */
settings.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: settings.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceSettingsController::settings
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceSettingsController.php:19
 * @route '/workspace/settings'
 */
settings.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: settings.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceSettingsController::settings
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceSettingsController.php:19
 * @route '/workspace/settings'
 */
    const settingsForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: settings.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceSettingsController::settings
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceSettingsController.php:19
 * @route '/workspace/settings'
 */
        settingsForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: settings.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceSettingsController::settings
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceSettingsController.php:19
 * @route '/workspace/settings'
 */
        settingsForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: settings.url({
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    settings.form = settingsForm
/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::switchMethod
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:129
 * @route '/workspace/switch'
 */
export const switchMethod = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: switchMethod.url(options),
    method: 'post',
})

switchMethod.definition = {
    methods: ["post"],
    url: '/workspace/switch',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::switchMethod
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:129
 * @route '/workspace/switch'
 */
switchMethod.url = (options?: RouteQueryOptions) => {
    return switchMethod.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::switchMethod
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:129
 * @route '/workspace/switch'
 */
switchMethod.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: switchMethod.url(options),
    method: 'post',
})

    /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::switchMethod
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:129
 * @route '/workspace/switch'
 */
    const switchMethodForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: switchMethod.url(options),
        method: 'post',
    })

            /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::switchMethod
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:129
 * @route '/workspace/switch'
 */
        switchMethodForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: switchMethod.url(options),
            method: 'post',
        })
    
    switchMethod.form = switchMethodForm
/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::update
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:62
 * @route '/workspace/{slug}'
 */
export const update = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

update.definition = {
    methods: ["patch"],
    url: '/workspace/{slug}',
} satisfies RouteDefinition<["patch"]>

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::update
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:62
 * @route '/workspace/{slug}'
 */
update.url = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { slug: args }
    }

    
    if (Array.isArray(args)) {
        args = {
                    slug: args[0],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        slug: args.slug,
                }

    return update.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::update
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:62
 * @route '/workspace/{slug}'
 */
update.patch = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

    /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::update
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:62
 * @route '/workspace/{slug}'
 */
    const updateForm = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: update.url(args, {
                    [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                        _method: 'PATCH',
                        ...(options?.query ?? options?.mergeQuery ?? {}),
                    }
                }),
        method: 'post',
    })

            /**
* @see \App\Modules\Workspaces\Http\Controllers\WorkspaceWriteController::update
 * @see app/Modules/Workspaces/Http/Controllers/WorkspaceWriteController.php:62
 * @route '/workspace/{slug}'
 */
        updateForm.patch = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: update.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'PATCH',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'post',
        })
    
    update.form = updateForm
const workspace = {
    github: Object.assign(github, github),
teams: Object.assign(teams, teams),
members: Object.assign(members, members),
settings: Object.assign(settings, settings),
switch: Object.assign(switchMethod, switchMethod),
update: Object.assign(update, update),
invitations: Object.assign(invitations, invitations),
users: Object.assign(users, users),
requests: Object.assign(requests, requests),
}

export default workspace