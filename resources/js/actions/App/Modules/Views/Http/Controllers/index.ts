import IssueViewListController from './IssueViewListController'
import IssueViewWriteController from './IssueViewWriteController'
import IssueViewShowController from './IssueViewShowController'
const Controllers = {
    IssueViewListController: Object.assign(IssueViewListController, IssueViewListController),
IssueViewWriteController: Object.assign(IssueViewWriteController, IssueViewWriteController),
IssueViewShowController: Object.assign(IssueViewShowController, IssueViewShowController),
}

export default Controllers