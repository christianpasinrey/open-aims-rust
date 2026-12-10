import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../wayfinder'
import projects from './projects'
/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeListController::index
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeListController.php:18
 * @route '/initiatives'
 */
export const index = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/initiatives',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeListController::index
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeListController.php:18
 * @route '/initiatives'
 */
index.url = (options?: RouteQueryOptions) => {
    return index.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeListController::index
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeListController.php:18
 * @route '/initiatives'
 */
index.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})
/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeListController::index
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeListController.php:18
 * @route '/initiatives'
 */
index.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(options),
    method: 'head',
})

    /**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeListController::index
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeListController.php:18
 * @route '/initiatives'
 */
    const indexForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: index.url(options),
        method: 'get',
    })

            /**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeListController::index
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeListController.php:18
 * @route '/initiatives'
 */
        indexForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: index.url(options),
            method: 'get',
        })
            /**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeListController::index
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeListController.php:18
 * @route '/initiatives'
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
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::store
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:17
 * @route '/initiatives'
 */
export const store = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/initiatives',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::store
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:17
 * @route '/initiatives'
 */
store.url = (options?: RouteQueryOptions) => {
    return store.definition.url + queryParams(options)
}

/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::store
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:17
 * @route '/initiatives'
 */
store.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

    /**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::store
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:17
 * @route '/initiatives'
 */
    const storeForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
        action: store.url(options),
        method: 'post',
    })

            /**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::store
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:17
 * @route '/initiatives'
 */
        storeForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
            action: store.url(options),
            method: 'post',
        })
    
    store.form = storeForm
/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeDetailController::show
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeDetailController.php:19
 * @route '/initiatives/{slug}'
 */
export const show = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})

show.definition = {
    methods: ["get","head"],
    url: '/initiatives/{slug}',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeDetailController::show
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeDetailController.php:19
 * @route '/initiatives/{slug}'
 */
show.url = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return show.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeDetailController::show
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeDetailController.php:19
 * @route '/initiatives/{slug}'
 */
show.get = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})
/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeDetailController::show
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeDetailController.php:19
 * @route '/initiatives/{slug}'
 */
show.head = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: show.url(args, options),
    method: 'head',
})

    /**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeDetailController::show
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeDetailController.php:19
 * @route '/initiatives/{slug}'
 */
    const showForm = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: show.url(args, options),
        method: 'get',
    })

            /**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeDetailController::show
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeDetailController.php:19
 * @route '/initiatives/{slug}'
 */
        showForm.get = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url(args, options),
            method: 'get',
        })
            /**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeDetailController::show
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeDetailController.php:19
 * @route '/initiatives/{slug}'
 */
        showForm.head = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    show.form = showForm
/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::update
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:66
 * @route '/initiatives/{slug}'
 */
export const update = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

update.definition = {
    methods: ["patch"],
    url: '/initiatives/{slug}',
} satisfies RouteDefinition<["patch"]>

/**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::update
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:66
 * @route '/initiatives/{slug}'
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
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::update
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:66
 * @route '/initiatives/{slug}'
 */
update.patch = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

    /**
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::update
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:66
 * @route '/initiatives/{slug}'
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
* @see \App\Modules\Initiatives\Http\Controllers\InitiativeWriteController::update
 * @see app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:66
 * @route '/initiatives/{slug}'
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
const initiatives = {
    index: Object.assign(index, index),
store: Object.assign(store, store),
show: Object.assign(show, show),
update: Object.assign(update, update),
projects: Object.assign(projects, projects),
}

export default initiatives