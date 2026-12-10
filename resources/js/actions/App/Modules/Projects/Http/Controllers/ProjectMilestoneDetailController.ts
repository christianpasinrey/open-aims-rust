import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectMilestoneDetailController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectMilestoneDetailController.php:19
 * @route '/projects/{slug}/milestones/{milestone}'
 */
export const show = (args: { slug: string | number, milestone: string | number } | [slug: string | number, milestone: string | number ], options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})

show.definition = {
    methods: ["get","head"],
    url: '/projects/{slug}/milestones/{milestone}',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectMilestoneDetailController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectMilestoneDetailController.php:19
 * @route '/projects/{slug}/milestones/{milestone}'
 */
show.url = (args: { slug: string | number, milestone: string | number } | [slug: string | number, milestone: string | number ], options?: RouteQueryOptions) => {
    if (Array.isArray(args)) {
        args = {
                    slug: args[0],
                    milestone: args[1],
                }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
                        slug: args.slug,
                                milestone: args.milestone,
                }

    return show.definition.url
            .replace('{slug}', parsedArgs.slug.toString())
            .replace('{milestone}', parsedArgs.milestone.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Projects\Http\Controllers\ProjectMilestoneDetailController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectMilestoneDetailController.php:19
 * @route '/projects/{slug}/milestones/{milestone}'
 */
show.get = (args: { slug: string | number, milestone: string | number } | [slug: string | number, milestone: string | number ], options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})
/**
* @see \App\Modules\Projects\Http\Controllers\ProjectMilestoneDetailController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectMilestoneDetailController.php:19
 * @route '/projects/{slug}/milestones/{milestone}'
 */
show.head = (args: { slug: string | number, milestone: string | number } | [slug: string | number, milestone: string | number ], options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: show.url(args, options),
    method: 'head',
})

    /**
* @see \App\Modules\Projects\Http\Controllers\ProjectMilestoneDetailController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectMilestoneDetailController.php:19
 * @route '/projects/{slug}/milestones/{milestone}'
 */
    const showForm = (args: { slug: string | number, milestone: string | number } | [slug: string | number, milestone: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: show.url(args, options),
        method: 'get',
    })

            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectMilestoneDetailController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectMilestoneDetailController.php:19
 * @route '/projects/{slug}/milestones/{milestone}'
 */
        showForm.get = (args: { slug: string | number, milestone: string | number } | [slug: string | number, milestone: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url(args, options),
            method: 'get',
        })
            /**
* @see \App\Modules\Projects\Http\Controllers\ProjectMilestoneDetailController::show
 * @see app/Modules/Projects/Http/Controllers/ProjectMilestoneDetailController.php:19
 * @route '/projects/{slug}/milestones/{milestone}'
 */
        showForm.head = (args: { slug: string | number, milestone: string | number } | [slug: string | number, milestone: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    show.form = showForm
const ProjectMilestoneDetailController = { show }

export default ProjectMilestoneDetailController