import PlanRawController from './PlanRawController'
import Auth from './Auth'
import Settings from './Settings'
const Controllers = {
    PlanRawController: Object.assign(PlanRawController, PlanRawController),
Auth: Object.assign(Auth, Auth),
Settings: Object.assign(Settings, Settings),
}

export default Controllers