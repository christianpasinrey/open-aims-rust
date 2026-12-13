-- Cross-workspace reference audit of a database copied from the PHP app. COUNTS ONLY, no row contents.
--
-- Usage:  mysql -uroot <database> < tools/reference/audit-cross-workspace.sql
-- Re-run it against the cutover copy (read-only: SELECT statements only, nothing is written).
--
-- Part 1: for every foreign key between two workspace-owned tables (derived from
-- tests/fixtures/php/schema.json; the ownership path of each table follows the door's classification in
-- src/core/workspace.rs: `workspace_id` directly, or through the parent row, or for `plans` through the
-- polymorphic planable), the rows whose referenced row belongs to a different workspace than the
-- referencing row. A nonzero `cross_workspace_rows` is a finding: the door (CurrentWorkspace) fails closed
-- on such a row (500 or a nulled relation), it never shows the other workspace's row.
-- Foreign keys that ARE a table's ownership path are not listed (they cannot differ by definition);
-- soft-deleted rows are counted like any other row.
-- `issue_relations` is owned through `source_issue_id`, so its one cross check (the target in another
-- workspace) covers both ends: an incoming relation of an issue is the same row as the other issue's
-- outgoing one. The polymorphic `media`, `plans` and `graphs` have no foreign key to their owner: part 3
-- counts the rows whose owner row is missing or whose type names no owner PHP has (the door hides
-- `media` and `plans`; a graph stays visible in its workspace, D81), and graphs whose owner is of
-- another workspace. The graph tables' node references (`graph_references`, `graph_edges` against
-- their graph, `graph_nodes.parent_node_id` against the child) are part 1 lines. The GitHub tables
-- (Phase 5) are part 5.

SELECT 'attachments.comment_id -> comments' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM((SELECT c_iss.workspace_id FROM issues c_iss WHERE c_iss.id = c.issue_id) <> (SELECT p_iss.workspace_id FROM issues p_iss WHERE p_iss.id = p.issue_id)), 0) AS cross_workspace_rows
  FROM attachments c JOIN comments p ON p.id = c.comment_id
UNION ALL
SELECT 'comments.parent_comment_id -> comments' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM((SELECT c_iss.workspace_id FROM issues c_iss WHERE c_iss.id = c.issue_id) <> (SELECT p_iss.workspace_id FROM issues p_iss WHERE p_iss.id = p.issue_id)), 0) AS cross_workspace_rows
  FROM comments c JOIN comments p ON p.id = c.parent_comment_id
UNION ALL
SELECT 'github_linked_pull_requests.issue_id -> issues' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM((SELECT c_git.workspace_id FROM github_installations c_git WHERE c_git.id = c.installation_id) <> p.workspace_id), 0) AS cross_workspace_rows
  FROM github_linked_pull_requests c JOIN issues p ON p.id = c.issue_id
UNION ALL
SELECT 'github_pull_requests.head_branch_id -> github_branches' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM((SELECT (SELECT c_git_git.workspace_id FROM github_installations c_git_git WHERE c_git_git.id = c_git.installation_id) FROM github_repos c_git WHERE c_git.id = c.repo_id) <> (SELECT (SELECT p_git_git.workspace_id FROM github_installations p_git_git WHERE p_git_git.id = p_git.installation_id) FROM github_repos p_git WHERE p_git.id = p.repo_id)), 0) AS cross_workspace_rows
  FROM github_pull_requests c JOIN github_branches p ON p.id = c.head_branch_id
UNION ALL
SELECT 'graph_edges.source_node_id -> graph_nodes' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM((SELECT c_gra.workspace_id FROM graphs c_gra WHERE c_gra.id = c.graph_id) <> p.workspace_id), 0) AS cross_workspace_rows
  FROM graph_edges c JOIN graph_nodes p ON p.id = c.source_node_id
UNION ALL
SELECT 'graph_edges.target_node_id -> graph_nodes' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM((SELECT c_gra.workspace_id FROM graphs c_gra WHERE c_gra.id = c.graph_id) <> p.workspace_id), 0) AS cross_workspace_rows
  FROM graph_edges c JOIN graph_nodes p ON p.id = c.target_node_id
UNION ALL
SELECT 'graph_nodes.parent_node_id -> graph_nodes' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(c.workspace_id <> p.workspace_id), 0) AS cross_workspace_rows
  FROM graph_nodes c JOIN graph_nodes p ON p.id = c.parent_node_id
UNION ALL
SELECT 'graph_references.graph_node_id -> graph_nodes' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM((SELECT c_gra.workspace_id FROM graphs c_gra WHERE c_gra.id = c.graph_id) <> p.workspace_id), 0) AS cross_workspace_rows
  FROM graph_references c JOIN graph_nodes p ON p.id = c.graph_node_id
UNION ALL
SELECT 'initiative_projects.project_id -> projects' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM((SELECT c_ini.workspace_id FROM initiatives c_ini WHERE c_ini.id = c.initiative_id) <> p.workspace_id), 0) AS cross_workspace_rows
  FROM initiative_projects c JOIN projects p ON p.id = c.project_id
UNION ALL
SELECT 'initiatives.parent_initiative_id -> initiatives' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(c.workspace_id <> p.workspace_id), 0) AS cross_workspace_rows
  FROM initiatives c JOIN initiatives p ON p.id = c.parent_initiative_id
UNION ALL
SELECT 'issue_labels.label_id -> labels' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM((SELECT c_iss.workspace_id FROM issues c_iss WHERE c_iss.id = c.issue_id) <> (SELECT p_tea.workspace_id FROM teams p_tea WHERE p_tea.id = p.team_id)), 0) AS cross_workspace_rows
  FROM issue_labels c JOIN labels p ON p.id = c.label_id
UNION ALL
SELECT 'issue_relations.target_issue_id -> issues' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM((SELECT c_iss.workspace_id FROM issues c_iss WHERE c_iss.id = c.source_issue_id) <> p.workspace_id), 0) AS cross_workspace_rows
  FROM issue_relations c JOIN issues p ON p.id = c.target_issue_id
UNION ALL
SELECT 'issue_views.team_id -> teams' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(c.workspace_id <> p.workspace_id), 0) AS cross_workspace_rows
  FROM issue_views c JOIN teams p ON p.id = c.team_id
UNION ALL
SELECT 'issues.cycle_id -> cycles' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(c.workspace_id <> (SELECT p_tea.workspace_id FROM teams p_tea WHERE p_tea.id = p.team_id)), 0) AS cross_workspace_rows
  FROM issues c JOIN cycles p ON p.id = c.cycle_id
UNION ALL
SELECT 'issues.parent_issue_id -> issues' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(c.workspace_id <> p.workspace_id), 0) AS cross_workspace_rows
  FROM issues c JOIN issues p ON p.id = c.parent_issue_id
UNION ALL
SELECT 'issues.project_id -> projects' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(c.workspace_id <> p.workspace_id), 0) AS cross_workspace_rows
  FROM issues c JOIN projects p ON p.id = c.project_id
UNION ALL
SELECT 'issues.project_milestone_id -> project_milestones' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(c.workspace_id <> (SELECT p_pro.workspace_id FROM projects p_pro WHERE p_pro.id = p.project_id)), 0) AS cross_workspace_rows
  FROM issues c JOIN project_milestones p ON p.id = c.project_milestone_id
UNION ALL
SELECT 'issues.team_id -> teams' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(c.workspace_id <> p.workspace_id), 0) AS cross_workspace_rows
  FROM issues c JOIN teams p ON p.id = c.team_id
UNION ALL
SELECT 'issues.workflow_state_id -> workflow_states' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(c.workspace_id <> (SELECT p_tea.workspace_id FROM teams p_tea WHERE p_tea.id = p.team_id)), 0) AS cross_workspace_rows
  FROM issues c JOIN workflow_states p ON p.id = c.workflow_state_id
UNION ALL
SELECT 'project_labels.label_id -> labels' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM((SELECT c_pro.workspace_id FROM projects c_pro WHERE c_pro.id = c.project_id) <> (SELECT p_tea.workspace_id FROM teams p_tea WHERE p_tea.id = p.team_id)), 0) AS cross_workspace_rows
  FROM project_labels c JOIN labels p ON p.id = c.label_id
UNION ALL
SELECT 'project_teams.team_id -> teams' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM((SELECT c_pro.workspace_id FROM projects c_pro WHERE c_pro.id = c.project_id) <> p.workspace_id), 0) AS cross_workspace_rows
  FROM project_teams c JOIN teams p ON p.id = c.team_id;

-- Part 2 (informational, not an isolation leak by itself): the door's `Reference::member` columns. Rows
-- whose user is not (or no longer) a member of the row's workspace. PHP's web controllers accept any
-- existing user; the door refuses such users on create/update. Legitimate history (a member who left) counts.

SELECT 'issues.assignee_user_id -> member of the row''s workspace' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(NOT EXISTS (SELECT 1 FROM workspace_members m WHERE m.user_id = c.assignee_user_id AND m.workspace_id = c.workspace_id)), 0) AS not_a_member
  FROM issues c WHERE c.assignee_user_id IS NOT NULL
UNION ALL
SELECT 'issues.creator_user_id -> member of the row''s workspace' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(NOT EXISTS (SELECT 1 FROM workspace_members m WHERE m.user_id = c.creator_user_id AND m.workspace_id = c.workspace_id)), 0) AS not_a_member
  FROM issues c WHERE c.creator_user_id IS NOT NULL
UNION ALL
SELECT 'projects.lead_user_id -> member of the row''s workspace' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(NOT EXISTS (SELECT 1 FROM workspace_members m WHERE m.user_id = c.lead_user_id AND m.workspace_id = c.workspace_id)), 0) AS not_a_member
  FROM projects c WHERE c.lead_user_id IS NOT NULL
UNION ALL
SELECT 'projects.creator_user_id -> member of the row''s workspace' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(NOT EXISTS (SELECT 1 FROM workspace_members m WHERE m.user_id = c.creator_user_id AND m.workspace_id = c.workspace_id)), 0) AS not_a_member
  FROM projects c WHERE c.creator_user_id IS NOT NULL
UNION ALL
SELECT 'user_favourites.user_id -> member of the row''s workspace' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(NOT EXISTS (SELECT 1 FROM workspace_members m WHERE m.user_id = c.user_id AND m.workspace_id = c.workspace_id)), 0) AS not_a_member
  FROM user_favourites c WHERE c.user_id IS NOT NULL
UNION ALL
SELECT 'issue_activities.actor_user_id -> member of the row''s workspace' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(NOT EXISTS (SELECT 1 FROM workspace_members m WHERE m.user_id = c.actor_user_id AND m.workspace_id = (SELECT c_iss.workspace_id FROM issues c_iss WHERE c_iss.id = c.issue_id))), 0) AS not_a_member
  FROM issue_activities c WHERE c.actor_user_id IS NOT NULL
UNION ALL
SELECT 'plans.created_by_user_id -> member of the row''s workspace' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(NOT EXISTS (SELECT 1 FROM workspace_members m WHERE m.user_id = c.created_by_user_id AND m.workspace_id = (CASE c.planable_type WHEN 'App\\Modules\\Issues\\Models\\Issue' THEN (SELECT x.workspace_id FROM issues x WHERE x.id = c.planable_id) WHEN 'App\\Modules\\Projects\\Models\\Project' THEN (SELECT x.workspace_id FROM projects x WHERE x.id = c.planable_id) END))), 0) AS not_a_member
  FROM plans c WHERE c.created_by_user_id IS NOT NULL
UNION ALL
SELECT 'comments.user_id -> member of the row''s workspace' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(NOT EXISTS (SELECT 1 FROM workspace_members m WHERE m.user_id = c.user_id AND m.workspace_id = (SELECT c_iss.workspace_id FROM issues c_iss WHERE c_iss.id = c.issue_id))), 0) AS not_a_member
  FROM comments c WHERE c.user_id IS NOT NULL
UNION ALL
SELECT 'issue_relations.created_by_user_id -> member of the row''s workspace' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(NOT EXISTS (SELECT 1 FROM workspace_members m WHERE m.user_id = c.created_by_user_id AND m.workspace_id = (SELECT c_iss.workspace_id FROM issues c_iss WHERE c_iss.id = c.source_issue_id))), 0) AS not_a_member
  FROM issue_relations c WHERE c.created_by_user_id IS NOT NULL
UNION ALL
SELECT 'issue_resources.created_by_user_id -> member of the row''s workspace' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(NOT EXISTS (SELECT 1 FROM workspace_members m WHERE m.user_id = c.created_by_user_id AND m.workspace_id = (SELECT c_iss.workspace_id FROM issues c_iss WHERE c_iss.id = c.issue_id))), 0) AS not_a_member
  FROM issue_resources c WHERE c.created_by_user_id IS NOT NULL
UNION ALL
SELECT 'issue_subscriptions.user_id -> member of the row''s workspace' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(NOT EXISTS (SELECT 1 FROM workspace_members m WHERE m.user_id = c.user_id AND m.workspace_id = (SELECT c_iss.workspace_id FROM issues c_iss WHERE c_iss.id = c.issue_id))), 0) AS not_a_member
  FROM issue_subscriptions c WHERE c.user_id IS NOT NULL
UNION ALL
SELECT 'reactions.user_id -> member of the row''s workspace' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(NOT EXISTS (SELECT 1 FROM workspace_members m WHERE m.user_id = c.user_id AND m.workspace_id = (SELECT (SELECT c_iss.workspace_id FROM issues c_iss WHERE c_iss.id = c_com.issue_id) FROM comments c_com WHERE c_com.id = c.comment_id))), 0) AS not_a_member
  FROM reactions c WHERE c.user_id IS NOT NULL
UNION ALL
SELECT 'attachments.uploaded_by_user_id -> member of the row''s workspace' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(NOT EXISTS (SELECT 1 FROM workspace_members m WHERE m.user_id = c.uploaded_by_user_id AND m.workspace_id = (SELECT c_iss.workspace_id FROM issues c_iss WHERE c_iss.id = c.issue_id))), 0) AS not_a_member
  FROM attachments c WHERE c.uploaded_by_user_id IS NOT NULL
-- Phase 3 close-out: the members of projects, initiatives and views, and the authors of project
-- activity and of project and cycle resources.
UNION ALL
SELECT 'project_members.user_id -> member of the row''s workspace' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(NOT EXISTS (SELECT 1 FROM workspace_members m WHERE m.user_id = c.user_id AND m.workspace_id = (SELECT c_pro.workspace_id FROM projects c_pro WHERE c_pro.id = c.project_id))), 0) AS not_a_member
  FROM project_members c WHERE c.user_id IS NOT NULL
UNION ALL
SELECT 'project_activities.actor_user_id -> member of the row''s workspace' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(NOT EXISTS (SELECT 1 FROM workspace_members m WHERE m.user_id = c.actor_user_id AND m.workspace_id = (SELECT c_pro.workspace_id FROM projects c_pro WHERE c_pro.id = c.project_id))), 0) AS not_a_member
  FROM project_activities c WHERE c.actor_user_id IS NOT NULL
UNION ALL
SELECT 'project_resources.created_by_user_id -> member of the row''s workspace' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(NOT EXISTS (SELECT 1 FROM workspace_members m WHERE m.user_id = c.created_by_user_id AND m.workspace_id = (SELECT c_pro.workspace_id FROM projects c_pro WHERE c_pro.id = c.project_id))), 0) AS not_a_member
  FROM project_resources c WHERE c.created_by_user_id IS NOT NULL
UNION ALL
SELECT 'cycle_resources.created_by_user_id -> member of the row''s workspace' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(NOT EXISTS (SELECT 1 FROM workspace_members m WHERE m.user_id = c.created_by_user_id AND m.workspace_id = (SELECT (SELECT c_tea.workspace_id FROM teams c_tea WHERE c_tea.id = c_cyc.team_id) FROM cycles c_cyc WHERE c_cyc.id = c.cycle_id))), 0) AS not_a_member
  FROM cycle_resources c WHERE c.created_by_user_id IS NOT NULL
UNION ALL
SELECT 'initiatives.owner_user_id -> member of the row''s workspace' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(NOT EXISTS (SELECT 1 FROM workspace_members m WHERE m.user_id = c.owner_user_id AND m.workspace_id = c.workspace_id)), 0) AS not_a_member
  FROM initiatives c WHERE c.owner_user_id IS NOT NULL
UNION ALL
SELECT 'initiative_members.user_id -> member of the row''s workspace' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(NOT EXISTS (SELECT 1 FROM workspace_members m WHERE m.user_id = c.user_id AND m.workspace_id = (SELECT c_ini.workspace_id FROM initiatives c_ini WHERE c_ini.id = c.initiative_id))), 0) AS not_a_member
  FROM initiative_members c WHERE c.user_id IS NOT NULL
UNION ALL
SELECT 'issue_views.owner_user_id -> member of the row''s workspace' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(NOT EXISTS (SELECT 1 FROM workspace_members m WHERE m.user_id = c.owner_user_id AND m.workspace_id = c.workspace_id)), 0) AS not_a_member
  FROM issue_views c WHERE c.owner_user_id IS NOT NULL
-- Phase 4 close-out: the author of a graph.
UNION ALL
SELECT 'graphs.created_by_user_id -> member of the row''s workspace' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(NOT EXISTS (SELECT 1 FROM workspace_members m WHERE m.user_id = c.created_by_user_id AND m.workspace_id = c.workspace_id)), 0) AS not_a_member
  FROM graphs c WHERE c.created_by_user_id IS NOT NULL;

-- Part 3 (Phase 2 close-out): the polymorphic owners. An orphan is a row whose owner row is missing
-- or whose type names no owner PHP has (`media` of `IssueResource`, `ProjectResource` or
-- `CycleResource`; `plans` of `Issue` or `Project`). Project and cycle attachments are legitimate
-- rows (the port serves them from Phase 3) and are not counted. The door never shows an orphan; a
-- nonzero count is a row to look at before cleaning, not a leak.

SELECT 'media.model_id -> issue, project or cycle resources' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(CASE c.model_type
           WHEN 'App\\Modules\\Issues\\Models\\IssueResource' THEN NOT EXISTS (SELECT 1 FROM issue_resources x WHERE x.id = c.model_id)
           WHEN 'App\\Modules\\Projects\\Models\\ProjectResource' THEN NOT EXISTS (SELECT 1 FROM project_resources x WHERE x.id = c.model_id)
           WHEN 'App\\Modules\\Cycles\\Models\\CycleResource' THEN NOT EXISTS (SELECT 1 FROM cycle_resources x WHERE x.id = c.model_id)
           ELSE 1 END), 0) AS orphan_rows
  FROM media c
UNION ALL
SELECT 'plans.planable_id -> issues or projects' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(CASE c.planable_type
           WHEN 'App\\Modules\\Issues\\Models\\Issue' THEN NOT EXISTS (SELECT 1 FROM issues x WHERE x.id = c.planable_id)
           WHEN 'App\\Modules\\Projects\\Models\\Project' THEN NOT EXISTS (SELECT 1 FROM projects x WHERE x.id = c.planable_id)
           ELSE 1 END), 0) AS orphan_rows
  FROM plans c
-- Phase 4 close-out: the graphs' owners (`Issue`, `Project`, `ProjectMilestone`; PHP has no morph
-- map). A graph whose owner row is missing (PHP's force deletes left them: D68) or whose type names
-- no owner is an orphan; a graph whose owner belongs to another workspace is counted on its own line.
-- The port shows both kinds by id inside the graph's workspace (D81) and describes the owner `null`.
UNION ALL
SELECT 'graphs.owner_id -> issues, projects or milestones (missing, or unknown type)' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(CASE c.owner_type
           WHEN 'App\\Modules\\Issues\\Models\\Issue' THEN NOT EXISTS (SELECT 1 FROM issues x WHERE x.id = c.owner_id)
           WHEN 'App\\Modules\\Projects\\Models\\Project' THEN NOT EXISTS (SELECT 1 FROM projects x WHERE x.id = c.owner_id)
           WHEN 'App\\Modules\\Projects\\Models\\ProjectMilestone' THEN NOT EXISTS (SELECT 1 FROM project_milestones x WHERE x.id = c.owner_id)
           ELSE 1 END), 0) AS orphan_rows
  FROM graphs c;

-- Graphs whose owner is a row of another workspace (corrupt copies, not orphans: the owner exists),
-- in a statement of their own so the count prints under its own name (Phase 4 final fix wave).
SELECT 'graphs.owner_id -> an owner of another workspace' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM(CASE c.owner_type
           WHEN 'App\\Modules\\Issues\\Models\\Issue' THEN (SELECT x.workspace_id FROM issues x WHERE x.id = c.owner_id) <> c.workspace_id
           WHEN 'App\\Modules\\Projects\\Models\\Project' THEN (SELECT x.workspace_id FROM projects x WHERE x.id = c.owner_id) <> c.workspace_id
           WHEN 'App\\Modules\\Projects\\Models\\ProjectMilestone' THEN (SELECT (SELECT p.workspace_id FROM projects p WHERE p.id = x.project_id) FROM project_milestones x WHERE x.id = c.owner_id) <> c.workspace_id
           ELSE 0 END), 0) AS cross_workspace_owner_rows
  FROM graphs c;

-- Part 4 (Phase 3 close-out, informational): the schemes of stored link URLs. The pages link only
-- http(s) (`safeHref`); PHP's `url` rule (and the port's, the framework's) accepts many schemes, so a
-- row with another scheme is shown as text. Counts per table and scheme, no URL: the scheme is the
-- text before the first `:` only when it is an RFC 3986 scheme (a letter, then at most 31 letters,
-- digits, `+`, `.`, `-`), lower-cased, else `(none)` (Phase 4 close-out, review 3.13 m4: a URL with no
-- colon used to print whole); a payload `resource_url` is counted only when it is a JSON string (a
-- JSON `null` used to show as the scheme `null`).

SELECT 'issue_resources.url' AS source,
       CASE WHEN url REGEXP '^[A-Za-z][A-Za-z0-9+.-]{0,31}:' THEN LOWER(SUBSTRING_INDEX(url, ':', 1)) ELSE '(none)' END AS scheme,
       COUNT(*) AS rows_found
  FROM issue_resources WHERE url IS NOT NULL GROUP BY 2
UNION ALL
SELECT 'project_resources.url',
       CASE WHEN url REGEXP '^[A-Za-z][A-Za-z0-9+.-]{0,31}:' THEN LOWER(SUBSTRING_INDEX(url, ':', 1)) ELSE '(none)' END,
       COUNT(*)
  FROM project_resources WHERE url IS NOT NULL GROUP BY 2
UNION ALL
SELECT 'cycle_resources.url',
       CASE WHEN url REGEXP '^[A-Za-z][A-Za-z0-9+.-]{0,31}:' THEN LOWER(SUBSTRING_INDEX(url, ':', 1)) ELSE '(none)' END,
       COUNT(*)
  FROM cycle_resources WHERE url IS NOT NULL GROUP BY 2
UNION ALL
SELECT 'issue_activities.payload.resource_url',
       CASE WHEN u REGEXP '^[A-Za-z][A-Za-z0-9+.-]{0,31}:' THEN LOWER(SUBSTRING_INDEX(u, ':', 1)) ELSE '(none)' END,
       COUNT(*)
  FROM (SELECT JSON_UNQUOTE(JSON_EXTRACT(payload, '$.resource_url')) AS u FROM issue_activities
         WHERE JSON_TYPE(JSON_EXTRACT(payload, '$.resource_url')) = 'STRING') x GROUP BY 2
UNION ALL
SELECT 'project_activities.payload.resource_url',
       CASE WHEN u REGEXP '^[A-Za-z][A-Za-z0-9+.-]{0,31}:' THEN LOWER(SUBSTRING_INDEX(u, ':', 1)) ELSE '(none)' END,
       COUNT(*)
  FROM (SELECT JSON_UNQUOTE(JSON_EXTRACT(payload, '$.resource_url')) AS u FROM project_activities
         WHERE JSON_TYPE(JSON_EXTRACT(payload, '$.resource_url')) = 'STRING') x GROUP BY 2;

-- Part 5 (Phase 5, Task 5.0 fix round 1): the GitHub tables, counts only. The chain installation ->
-- repository -> branch / pull request is each table's ownership path (a foreign key each), so a chain
-- cannot cross workspaces by itself; what can is a pull request whose head branch is another
-- workspace's (part 1, `github_pull_requests.head_branch_id`), a legacy pull request link whose two
-- owners disagree (part 1, `github_linked_pull_requests.issue_id`, repeated here under its own name),
-- and a `github_links` row, which has no foreign key at either end: an unknown type, a missing end, or
-- two ends of different workspaces. The door never shows nor deletes such a link (D102). Deliveries
-- with no installation belong to no workspace (informational).

SELECT 'github_linked_pull_requests: issue and installation of different workspaces' AS relation, COUNT(*) AS rows_checked,
       COALESCE(SUM((SELECT x.workspace_id FROM issues x WHERE x.id = c.issue_id) <> (SELECT i.workspace_id FROM github_installations i WHERE i.id = c.installation_id)), 0) AS finding_rows
  FROM github_linked_pull_requests c
UNION ALL
SELECT 'github_links: unknown linkable_type or source_type', COUNT(*),
       COALESCE(SUM(c.linkable_type NOT IN ('App\\Modules\\Issues\\Models\\Issue', 'App\\Modules\\Projects\\Models\\Project')
                    OR c.source_type NOT IN ('branch', 'pull_request')), 0)
  FROM github_links c
UNION ALL
SELECT 'github_links.linkable_id -> issues or projects (missing)', COUNT(*),
       COALESCE(SUM(CASE c.linkable_type
           WHEN 'App\\Modules\\Issues\\Models\\Issue' THEN NOT EXISTS (SELECT 1 FROM issues x WHERE x.id = c.linkable_id)
           WHEN 'App\\Modules\\Projects\\Models\\Project' THEN NOT EXISTS (SELECT 1 FROM projects x WHERE x.id = c.linkable_id)
           ELSE 0 END), 0)
  FROM github_links c
UNION ALL
SELECT 'github_links.source_id -> branches or pull requests (missing)', COUNT(*),
       COALESCE(SUM(CASE c.source_type
           WHEN 'branch' THEN NOT EXISTS (SELECT 1 FROM github_branches x WHERE x.id = c.source_id)
           WHEN 'pull_request' THEN NOT EXISTS (SELECT 1 FROM github_pull_requests x WHERE x.id = c.source_id)
           ELSE 0 END), 0)
  FROM github_links c
UNION ALL
SELECT 'github_links: linkable and source of different workspaces', COUNT(*),
       COALESCE(SUM(
           (CASE c.linkable_type
               WHEN 'App\\Modules\\Issues\\Models\\Issue' THEN (SELECT x.workspace_id FROM issues x WHERE x.id = c.linkable_id)
               WHEN 'App\\Modules\\Projects\\Models\\Project' THEN (SELECT x.workspace_id FROM projects x WHERE x.id = c.linkable_id)
           END)
           <>
           (CASE c.source_type
               WHEN 'branch' THEN (SELECT i.workspace_id FROM github_branches b JOIN github_repos r ON r.id = b.repo_id JOIN github_installations i ON i.id = r.installation_id WHERE b.id = c.source_id)
               WHEN 'pull_request' THEN (SELECT i.workspace_id FROM github_pull_requests p JOIN github_repos r ON r.id = p.repo_id JOIN github_installations i ON i.id = r.installation_id WHERE p.id = c.source_id)
           END)), 0)
  FROM github_links c
UNION ALL
SELECT 'github_webhook_events with no installation (no workspace; informational)', COUNT(*),
       COALESCE(SUM(c.installation_id IS NULL), 0)
  FROM github_webhook_events c;
