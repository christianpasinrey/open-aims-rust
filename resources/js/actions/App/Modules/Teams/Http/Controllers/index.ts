import TeamWriteController from './TeamWriteController'
import TeamListController from './TeamListController'
import LabelPreviewController from './LabelPreviewController'
import LabelWriteController from './LabelWriteController'
import TeamMemberListController from './TeamMemberListController'
import TeamMemberWriteController from './TeamMemberWriteController'
import TeamSettingsController from './TeamSettingsController'
const Controllers = {
    TeamWriteController: Object.assign(TeamWriteController, TeamWriteController),
TeamListController: Object.assign(TeamListController, TeamListController),
LabelPreviewController: Object.assign(LabelPreviewController, LabelPreviewController),
LabelWriteController: Object.assign(LabelWriteController, LabelWriteController),
TeamMemberListController: Object.assign(TeamMemberListController, TeamMemberListController),
TeamMemberWriteController: Object.assign(TeamMemberWriteController, TeamMemberWriteController),
TeamSettingsController: Object.assign(TeamSettingsController, TeamSettingsController),
}

export default Controllers