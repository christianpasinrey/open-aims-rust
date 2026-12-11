import InitiativeListController from './InitiativeListController'
import InitiativeWriteController from './InitiativeWriteController'
import InitiativeDetailController from './InitiativeDetailController'
const Controllers = {
    InitiativeListController: Object.assign(InitiativeListController, InitiativeListController),
InitiativeWriteController: Object.assign(InitiativeWriteController, InitiativeWriteController),
InitiativeDetailController: Object.assign(InitiativeDetailController, InitiativeDetailController),
}

export default Controllers