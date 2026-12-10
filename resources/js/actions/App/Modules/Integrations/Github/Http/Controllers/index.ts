import GithubAppController from './GithubAppController'
import GithubIntegrationSettingsController from './GithubIntegrationSettingsController'
import GithubLinkController from './GithubLinkController'
const Controllers = {
    GithubAppController: Object.assign(GithubAppController, GithubAppController),
GithubIntegrationSettingsController: Object.assign(GithubIntegrationSettingsController, GithubIntegrationSettingsController),
GithubLinkController: Object.assign(GithubLinkController, GithubLinkController),
}

export default Controllers