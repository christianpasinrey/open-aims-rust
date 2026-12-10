import ProfileController from './ProfileController'
import SecurityController from './SecurityController'
import DeveloperController from './DeveloperController'
import PersonalTokenController from './PersonalTokenController'
const Settings = {
    ProfileController: Object.assign(ProfileController, ProfileController),
SecurityController: Object.assign(SecurityController, SecurityController),
DeveloperController: Object.assign(DeveloperController, DeveloperController),
PersonalTokenController: Object.assign(PersonalTokenController, PersonalTokenController),
}

export default Settings