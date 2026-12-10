import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectPreviewController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectPreviewController.php:15
 * @route '/projects/{slug}/preview'
 */
export const show = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})

show.definition = {
    methods: ["get","head"],
    url: '/projects/{slug}/preview',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectPreviewController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectPreviewController.php:15
 * @route '/projects/{slug}/preview'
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
* @see \App\Modules\Projects\Http\Controllers\ProjectPreviewController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectPreviewController.php:15
 * @route '/projects/{slug}/preview'
 */
show.get = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectPreviewController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectPreviewController.php:15
 * @route '/projects/{slug}/preview'
 */
show.head = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: show.url(args, options),
    method: 'head',
})

    /**
* @see \App\Modules\Projects\Http\Controllers\ProjectPreviewController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectPreviewController.php:15
 * @route '/projects/{slug}/preview'
 */
    const showForm = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: show.url(args, options),
        method: 'get',
    })

            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectPreviewController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectPreviewController.php:15
 * @route '/projects/{slug}/preview'
 */
        showForm.get = (args: { slug: string | number } | [slug: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url(args, options),
            method: 'get',
        })
            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectPreviewController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectPreviewController.php:15
 * @route '/projects/{slug}/preview'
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
const ProjectPreviewController = { show }

export default ProjectPreviewController