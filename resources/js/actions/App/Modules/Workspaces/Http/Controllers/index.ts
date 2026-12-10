import InvitationAcceptController from './InvitationAcceptController'
import OnboardingController from './OnboardingController'
import WorkspaceMembersPageController from './WorkspaceMembersPageController'
import WorkspaceSettingsController from './WorkspaceSettingsController'
import WorkspaceWriteController from './WorkspaceWriteController'
import InvitationWriteController from './InvitationWriteController'
import WorkspaceUserSearchController from './WorkspaceUserSearchController'
import WorkspaceDiscoveryController from './WorkspaceDiscoveryController'
import JoinRequestController from './JoinRequestController'
import InvitationInboxController from './InvitationInboxController'
const Controllers = {
    InvitationAcceptController: Object.assign(InvitationAcceptController, InvitationAcceptController),
OnboardingController: Object.assign(OnboardingController, OnboardingController),
WorkspaceMembersPageController: Object.assign(WorkspaceMembersPageController, WorkspaceMembersPageController),
WorkspaceSettingsController: Object.assign(WorkspaceSettingsController, WorkspaceSettingsController),
WorkspaceWriteController: Object.assign(WorkspaceWriteController, WorkspaceWriteController),
InvitationWriteController: Object.assign(InvitationWriteController, InvitationWriteController),
WorkspaceUserSearchController: Object.assign(WorkspaceUserSearchController, WorkspaceUserSearchController),
WorkspaceDiscoveryController: Object.assign(WorkspaceDiscoveryController, WorkspaceDiscoveryController),
JoinRequestController: Object.assign(JoinRequestController, JoinRequestController),
InvitationInboxController: Object.assign(InvitationInboxController, InvitationInboxController),
}

export default Controllers