import MapPageController from './MapPageController'
import OwnerGraphsController from './OwnerGraphsController'
import GraphMapController from './GraphMapController'
import GraphShowController from './GraphShowController'
import GraphImpactController from './GraphImpactController'
const Controllers = {
    MapPageController: Object.assign(MapPageController, MapPageController),
OwnerGraphsController: Object.assign(OwnerGraphsController, OwnerGraphsController),
GraphMapController: Object.assign(GraphMapController, GraphMapController),
GraphShowController: Object.assign(GraphShowController, GraphShowController),
GraphImpactController: Object.assign(GraphImpactController, GraphImpactController),
}

export default Controllers