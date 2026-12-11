import ProjectListController from './ProjectListController'
import ProjectWriteController from './ProjectWriteController'
import ProjectPreviewController from './ProjectPreviewController'
import ProjectDetailController from './ProjectDetailController'
import ProjectMilestoneDetailController from './ProjectMilestoneDetailController'
import ProjectResourceController from './ProjectResourceController'
import TrashController from './TrashController'
const Controllers = {
    ProjectListController: Object.assign(ProjectListController, ProjectListController),
ProjectWriteController: Object.assign(ProjectWriteController, ProjectWriteController),
ProjectPreviewController: Object.assign(ProjectPreviewController, ProjectPreviewController),
ProjectDetailController: Object.assign(ProjectDetailController, ProjectDetailController),
ProjectMilestoneDetailController: Object.assign(ProjectMilestoneDetailController, ProjectMilestoneDetailController),
ProjectResourceController: Object.assign(ProjectResourceController, ProjectResourceController),
TrashController: Object.assign(TrashController, TrashController),
}

export default Controllers