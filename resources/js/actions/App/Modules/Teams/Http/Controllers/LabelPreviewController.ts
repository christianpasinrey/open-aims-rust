import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../../wayfinder'
/**
* @see \App\Modules\Teams\Http\Controllers\LabelPreviewController::show
 * @see app/Modules/Teams/Http/Controllers/LabelPreviewController.php:15
 * @route '/labels/{id}/preview'
 */
export const show = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})

show.definition = {
    methods: ["get","head"],
    url: '/labels/{id}/preview',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Modules\Teams\Http\Controllers\LabelPreviewController::show
 * @see app/Modules/Teams/Http/Controllers/LabelPreviewController.php:15
 * @route '/labels/{id}/preview'
 */
show.url = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions) => {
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

    return show.definition.url
            .replace('{id}', parsedArgs.id.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Modules\Teams\Http\Controllers\LabelPreviewController::show
 * @see app/Modules/Teams/Http/Controllers/LabelPreviewController.php:15
 * @route '/labels/{id}/preview'
 */
show.get = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})
/**
* @see \App\Modules\Teams\Http\Controllers\LabelPreviewController::show
 * @see app/Modules/Teams/Http/Controllers/LabelPreviewController.php:15
 * @route '/labels/{id}/preview'
 */
show.head = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: show.url(args, options),
    method: 'head',
})

    /**
* @see \App\Modules\Teams\Http\Controllers\LabelPreviewController::show
 * @see app/Modules/Teams/Http/Controllers/LabelPreviewController.php:15
 * @route '/labels/{id}/preview'
 */
    const showForm = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
        action: show.url(args, options),
        method: 'get',
    })

            /**
* @see \App\Modules\Teams\Http\Controllers\LabelPreviewController::show
 * @see app/Modules/Teams/Http/Controllers/LabelPreviewController.php:15
 * @route '/labels/{id}/preview'
 */
        showForm.get = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url(args, options),
            method: 'get',
        })
            /**
* @see \App\Modules\Teams\Http\Controllers\LabelPreviewController::show
 * @see app/Modules/Teams/Http/Controllers/LabelPreviewController.php:15
 * @route '/labels/{id}/preview'
 */
        showForm.head = (args: { id: string | number } | [id: string | number ] | string | number, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
            action: show.url(args, {
                        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
                            _method: 'HEAD',
                            ...(options?.query ?? options?.mergeQuery ?? {}),
                        }
                    }),
            method: 'get',
        })
    
    show.form = showForm
const LabelPreviewController = { show }

export default LabelPreviewController