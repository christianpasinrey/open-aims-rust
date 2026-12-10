import IssueListController from './IssueListController'
import IssueWriteController from './IssueWriteController'
import IssuePreviewController from './IssuePreviewController'
import IssueDetailController from './IssueDetailController'
import IssueResourceController from './IssueResourceController'
import InboxController from './InboxController'
const Controllers = {
    IssueListController: Object.assign(IssueListController, IssueListController),
IssueWriteController: Object.assign(IssueWriteController, IssueWriteController),
IssuePreviewController: Object.assign(IssuePreviewController, IssuePreviewController),
IssueDetailController: Object.assign(IssueDetailController, IssueDetailController),
IssueResourceController: Object.assign(IssueResourceController, IssueResourceController),
InboxController: Object.assign(InboxController, InboxController),
}

export default Controllers