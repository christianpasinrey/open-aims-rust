import CycleListController from './CycleListController'
import CycleWriteController from './CycleWriteController'
import CycleDetailController from './CycleDetailController'
import CycleResourceController from './CycleResourceController'
const Controllers = {
    CycleListController: Object.assign(CycleListController, CycleListController),
CycleWriteController: Object.assign(CycleWriteController, CycleWriteController),
CycleDetailController: Object.assign(CycleDetailController, CycleDetailController),
CycleResourceController: Object.assign(CycleResourceController, CycleResourceController),
}

export default Controllers