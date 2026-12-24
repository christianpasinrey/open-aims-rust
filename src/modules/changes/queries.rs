//! What the pull requests of issues touched, and where the code of a workspace is moving.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use laravel::time::Timestamp;
use laravel::time::ToSpan;
use serde_json::{Value, json};

use super::models::PullRequestFile;
use crate::core::workspace::CurrentWorkspace;
use crate::models::php_date::iso8601;
use crate::modules::github::models::{
    GithubInstallation, GithubLink, GithubPullRequest, GithubRepo, LINKABLE_ISSUE, SOURCE_PULL_REQUEST,
};
use crate::modules::issues::models::Issue;
use crate::modules::teams::models::Team;

const OPEN: &str = "open";
const FILES_NAMED: usize = 8;
const TESTS_NAMED: usize = 30;
const ISSUES_NAMED: usize = 6;
const MODULES_IN_A_LINE: usize = 4;

/// An issue a pull request is linked to.
struct Work {
    identifier: String,
    title: String,
    /// The issue its variants come from, or itself. Branches of one family touch the same files on
    /// purpose.
    family: u64,
}

fn family_of(issue: &Issue) -> u64 {
    match (&issue.variant_label, issue.parent_issue_id) {
        (Some(_), Some(intent)) => intent,
        _ => issue.id,
    }
}

type WorkByPull = HashMap<u64, Vec<Work>>;

async fn work_of(ws: &CurrentWorkspace, pull_ids: Vec<u64>) -> laravel::Result<WorkByPull> {
    let links = ws
        .query::<GithubLink>()
        .filter(
            GithubLink::source_type.eq(SOURCE_PULL_REQUEST)
                & GithubLink::linkable_type.eq(LINKABLE_ISSUE)
                & GithubLink::source_id.is_in(pull_ids),
        )
        .order_by(GithubLink::id)
        .get()
        .await?;
    let ids: Vec<u64> = links.iter().map(|link| link.linkable_id).collect();
    let issues: HashMap<u64, Issue> = ws
        .query::<Issue>()
        .filter(Issue::id.is_in(ids))
        .get()
        .await?
        .into_iter()
        .map(|issue| (issue.id, issue))
        .collect();
    let keys: HashMap<u64, String> = ws
        .query::<Team>()
        .get()
        .await?
        .into_iter()
        .map(|team| (team.id, team.key))
        .collect();
    let mut work = WorkByPull::new();
    for link in links {
        if let Some(issue) = issues.get(&link.linkable_id) {
            let key = keys.get(&issue.team_id).map_or("ISSUE", String::as_str);
            work.entry(link.source_id).or_default().push(Work {
                identifier: format!("{key}-{}", issue.number),
                title: issue.title.clone(),
                family: family_of(issue),
            });
        }
    }
    Ok(work)
}

fn named(work: &WorkByPull, pull: u64) -> Vec<Value> {
    work.get(&pull)
        .into_iter()
        .flatten()
        .map(|work| json!({ "identifier": work.identifier, "title": work.title }))
        .collect()
}

fn families(work: &WorkByPull, pull: u64) -> HashSet<u64> {
    work.get(&pull).into_iter().flatten().map(|work| work.family).collect()
}

/// Without lockfiles nor generated code.
async fn files_of(ws: &CurrentWorkspace, pull_ids: Vec<u64>) -> laravel::Result<Vec<PullRequestFile>> {
    ws.query::<PullRequestFile>()
        .filter(PullRequestFile::pull_request_id.is_in(pull_ids) & PullRequestFile::is_noise.eq(false))
        .order_by(PullRequestFile::id)
        .get()
        .await
}

fn paths<'a>(files: impl IntoIterator<Item = &'a PullRequestFile>) -> BTreeSet<&'a str> {
    files.into_iter().map(|file| file.path.as_str()).collect()
}

fn lines(files: &[&PullRequestFile]) -> u64 {
    files.iter().map(|file| file.lines()).sum()
}

fn by_module<'a>(files: &[&'a PullRequestFile]) -> Vec<(&'a str, Vec<&'a PullRequestFile>)> {
    let mut modules: BTreeMap<&str, Vec<&PullRequestFile>> = BTreeMap::new();
    for file in files {
        modules.entry(file.module.as_str()).or_default().push(file);
    }
    let mut modules: Vec<_> = modules.into_iter().collect();
    modules.sort_by_key(|(_, files)| std::cmp::Reverse(lines(files)));
    modules
}

/// Code changed and no test anywhere.
fn is_untested(files: &[&PullRequestFile]) -> bool {
    !files.is_empty() && !files.iter().any(|file| file.is_test)
}

fn reference(pull: &GithubPullRequest) -> Value {
    json!({ "number": pull.number, "title": pull.title, "url": pull.html_url })
}

/// What the pull requests of an issue touched.
pub struct Touched {
    pub pulls: usize,
    pub files: usize,
    pub modules: Vec<String>,
    pub untested: bool,
    pub tests: usize,
    pub collisions: usize,
    pub pending: bool,
    json: Value,
}

impl Touched {
    pub fn json(&self) -> Value {
        self.json.clone()
    }

    /// What fits in a line of `/decide`.
    pub fn line(&self) -> Value {
        json!({
            "files": self.files,
            "modules": self.modules.iter().take(MODULES_IN_A_LINE).collect::<Vec<_>>(),
            "untested": self.untested,
            "tests": self.tests,
            "collisions": self.collisions,
        })
    }
}

pub async fn touched_by(ws: &CurrentWorkspace, issue: &Issue) -> laravel::Result<Option<Touched>> {
    Ok(touched_by_each(ws, &[issue]).await?.remove(&issue.id))
}

/// By issue; one without pull requests is left out.
pub async fn touched_by_each(ws: &CurrentWorkspace, issues: &[&Issue]) -> laravel::Result<HashMap<u64, Touched>> {
    let ids: Vec<u64> = issues.iter().map(|issue| issue.id).collect();
    let links = ws
        .query::<GithubLink>()
        .filter(
            GithubLink::source_type.eq(SOURCE_PULL_REQUEST)
                & GithubLink::linkable_type.eq(LINKABLE_ISSUE)
                & GithubLink::linkable_id.is_in(ids),
        )
        .get()
        .await?;
    if links.is_empty() {
        return Ok(HashMap::new());
    }
    let own_ids: Vec<u64> = links.iter().map(|link| link.source_id).collect();
    let mut own = ws
        .query::<GithubPullRequest>()
        .filter(GithubPullRequest::id.is_in(own_ids.clone()))
        .get()
        .await?;
    own.sort_by_key(|pull| std::cmp::Reverse((pull.opened_at, pull.id)));
    let files = files_of(ws, own_ids).await?;
    let others = Others::sharing(ws, &own, &files).await?;

    Ok(issues
        .iter()
        .filter_map(|issue| {
            let linked: HashSet<u64> = links
                .iter()
                .filter(|link| link.linkable_id == issue.id)
                .map(|link| link.source_id)
                .collect();
            let pulls: Vec<&GithubPullRequest> = own.iter().filter(|pull| linked.contains(&pull.id)).collect();
            let files: Vec<&PullRequestFile> = files
                .iter()
                .filter(|file| linked.contains(&file.pull_request_id))
                .collect();
            (!pulls.is_empty()).then(|| {
                (
                    issue.id,
                    touched(&pulls, &files, others.collisions(issue, &pulls, &files)),
                )
            })
        })
        .collect())
}

fn touched(pulls: &[&GithubPullRequest], files: &[&PullRequestFile], collisions: Vec<Value>) -> Touched {
    let modules = by_module(files);
    let tests = paths(files.iter().copied().filter(|file| file.is_test));
    let count = paths(files.iter().copied()).len();
    let untested = is_untested(files);
    let pending = pulls.iter().any(|pull| pull.files_synced_at.is_none());
    let json = json!({
        "prs": pulls.iter().map(|pull| {
            let mut json = reference(pull);
            json["state"] = json!(if pull.merged { "merged" } else { pull.state.as_str() });
            json["files_synced_at"] = json!(pull.files_synced_at.as_ref().map(iso8601));
            json["truncated"] = json!(pull.files_truncated);
            json
        }).collect::<Vec<_>>(),
        "files": count,
        "lines": lines(files),
        "modules": modules.iter().map(|(module, files)| json!({
            "module": module,
            "files": paths(files.iter().copied()).len(),
            "lines": lines(files),
            "tests": paths(files.iter().copied().filter(|file| file.is_test)).len(),
        })).collect::<Vec<_>>(),
        "tests": tests.iter().take(TESTS_NAMED).collect::<Vec<_>>(),
        "untested": untested,
        "collisions": collisions,
        "synced_at": last_reading(pulls.iter().copied()),
        "pending": pending,
    });
    Touched {
        pulls: pulls.len(),
        files: count,
        modules: modules.iter().map(|(module, _)| (*module).to_owned()).collect(),
        untested,
        tests: tests.len(),
        collisions: collisions.len(),
        pending,
        json,
    }
}

fn last_reading<'a>(pulls: impl Iterator<Item = &'a GithubPullRequest>) -> Option<String> {
    pulls
        .filter_map(|pull| pull.files_synced_at.as_ref())
        .max()
        .map(iso8601)
}

/// The open pull requests with files in common with some others.
struct Others {
    pulls: Vec<GithubPullRequest>,
    files: Vec<PullRequestFile>,
    work: WorkByPull,
}

impl Others {
    async fn sharing(
        ws: &CurrentWorkspace,
        own: &[GithubPullRequest],
        files: &[PullRequestFile],
    ) -> laravel::Result<Self> {
        let open: HashSet<u64> = own
            .iter()
            .filter(|pull| pull.state == OPEN)
            .map(|pull| pull.id)
            .collect();
        let hashes: HashSet<String> = files
            .iter()
            .filter(|file| open.contains(&file.pull_request_id))
            .map(|file| file.path_hash.clone())
            .collect();
        if hashes.is_empty() {
            return Ok(Self {
                pulls: Vec::new(),
                files: Vec::new(),
                work: WorkByPull::new(),
            });
        }
        let pulls = ws
            .query::<GithubPullRequest>()
            .filter(GithubPullRequest::state.eq(OPEN))
            .order_by(GithubPullRequest::id)
            .get()
            .await?;
        let files = ws
            .query::<PullRequestFile>()
            .filter(
                PullRequestFile::path_hash.is_in(hashes.into_iter().collect::<Vec<_>>())
                    & PullRequestFile::pull_request_id.is_in(pulls.iter().map(|pull| pull.id).collect::<Vec<_>>()),
            )
            .order_by(PullRequestFile::path)
            .get()
            .await?;
        let work = work_of(ws, files.iter().map(|file| file.pull_request_id).collect()).await?;
        Ok(Self { pulls, files, work })
    }

    fn collisions(&self, issue: &Issue, pulls: &[&GithubPullRequest], files: &[&PullRequestFile]) -> Vec<Value> {
        let open: HashSet<u64> = pulls
            .iter()
            .filter(|pull| pull.state == OPEN)
            .map(|pull| pull.id)
            .collect();
        let mine: HashSet<&str> = files
            .iter()
            .filter(|file| open.contains(&file.pull_request_id))
            .map(|file| file.path_hash.as_str())
            .collect();
        let linked: HashSet<u64> = pulls.iter().map(|pull| pull.id).collect();
        let family = family_of(issue);
        let mut found: Vec<(usize, Value)> = self
            .pulls
            .iter()
            .filter(|pull| !linked.contains(&pull.id) && !families(&self.work, pull.id).contains(&family))
            .filter_map(|pull| {
                let shared = paths(
                    self.files
                        .iter()
                        .filter(|file| file.pull_request_id == pull.id && mine.contains(file.path_hash.as_str())),
                );
                (!shared.is_empty()).then(|| {
                    let json = json!({
                        "pr": reference(pull),
                        "issues": named(&self.work, pull.id),
                        "files": shared.iter().take(FILES_NAMED).collect::<Vec<_>>(),
                        "count": shared.len(),
                    });
                    (shared.len(), json)
                })
            })
            .collect();
        found.sort_by_key(|(count, _)| std::cmp::Reverse(*count));
        found.into_iter().map(|(_, json)| json).collect()
    }
}

/// The change map of a workspace.
pub struct Map {
    pub days: i64,
    pub connected: bool,
    pub repos: u64,
    pub pulls: usize,
    pub open: usize,
    pub modules: Vec<String>,
    pub collisions: usize,
    json: Value,
}

impl Map {
    pub fn json(&self) -> Value {
        self.json.clone()
    }

    pub async fn of(ws: &CurrentWorkspace, days: i64) -> laravel::Result<Self> {
        let installations = ws
            .query::<GithubInstallation>()
            .filter(GithubInstallation::suspended_at.is_null())
            .pluck(GithubInstallation::id)
            .await?;
        let connected = !installations.is_empty();
        let repos = ws
            .query::<GithubRepo>()
            .filter(GithubRepo::installation_id.is_in(installations))
            .count()
            .await?;
        let since: Timestamp = (laravel::now() - days.days()).timestamp();
        let pulls = ws
            .query::<GithubPullRequest>()
            .filter(
                GithubPullRequest::state.eq(OPEN)
                    | GithubPullRequest::merged_at.ge(since)
                    | GithubPullRequest::closed_at.ge(since),
            )
            .order_by(GithubPullRequest::id)
            .get()
            .await?;
        let ids: Vec<u64> = pulls.iter().map(|pull| pull.id).collect();
        let files = files_of(ws, ids.clone()).await?;
        let work = work_of(ws, ids).await?;
        let files: Vec<&PullRequestFile> = files.iter().collect();
        let by_id: HashMap<u64, &GithubPullRequest> = pulls.iter().map(|pull| (pull.id, pull)).collect();

        let mut by_pull: HashMap<u64, Vec<&PullRequestFile>> = HashMap::new();
        for &file in &files {
            by_pull.entry(file.pull_request_id).or_default().push(file);
        }
        let untested: HashSet<u64> = by_pull
            .iter()
            .filter(|(_, files)| is_untested(files))
            .map(|(&id, _)| id)
            .collect();

        let modules = by_module(&files);
        let collisions = collisions(&files, &by_id, &work);
        let open = pulls.iter().filter(|pull| pull.state == OPEN).count();
        let json = json!({
            "days": days,
            "status": { "connected": connected, "repos": repos },
            "prs": {
                "total": pulls.len(),
                "open": open,
                "pending": pulls.iter().filter(|pull| pull.files_synced_at.is_none()).count(),
            },
            "collisions": collisions,
            "modules": modules.iter()
                .map(|(module, files)| activity(module, files, &by_id, &work, &untested))
                .collect::<Vec<_>>(),
            "synced_at": last_reading(pulls.iter()),
        });
        Ok(Self {
            days,
            connected,
            repos,
            pulls: pulls.len(),
            open,
            modules: modules.iter().map(|(module, _)| (*module).to_owned()).collect(),
            collisions: collisions.len(),
            json,
        })
    }
}

fn activity(
    module: &str,
    files: &[&PullRequestFile],
    pulls: &HashMap<u64, &GithubPullRequest>,
    work: &WorkByPull,
    untested: &HashSet<u64>,
) -> Value {
    let ids: BTreeSet<u64> = files.iter().map(|file| file.pull_request_id).collect();
    let mut seen = HashSet::new();
    let issues: Vec<Value> = ids
        .iter()
        .flat_map(|id| work.get(id).into_iter().flatten())
        .filter(|work| seen.insert(work.identifier.as_str()))
        .take(ISSUES_NAMED)
        .map(|work| json!({ "identifier": work.identifier, "title": work.title }))
        .collect();
    let last = ids
        .iter()
        .filter_map(|id| pulls.get(id))
        .filter_map(|pull| pull.merged_at.as_ref().or(pull.opened_at.as_ref()))
        .max();
    json!({
        "module": module,
        "prs": ids.len(),
        "open": ids.iter().filter(|id| pulls.get(id).is_some_and(|pull| pull.state == OPEN)).count(),
        "files": paths(files.iter().copied()).len(),
        "lines": lines(files),
        "test_share": files.iter().filter(|file| file.is_test).count() * 100 / files.len().max(1),
        "untested_prs": ids.iter().filter(|id| untested.contains(id)).count(),
        "issues": issues,
        "last": last.map(iso8601),
    })
}

/// Each pair of open pull requests with files in common.
fn collisions(files: &[&PullRequestFile], pulls: &HashMap<u64, &GithubPullRequest>, work: &WorkByPull) -> Vec<Value> {
    let mut by_path: HashMap<&str, (&str, BTreeSet<u64>)> = HashMap::new();
    for file in files {
        if pulls.get(&file.pull_request_id).is_some_and(|pull| pull.state == OPEN) {
            by_path
                .entry(&file.path_hash)
                .or_insert_with(|| (&file.path, BTreeSet::new()))
                .1
                .insert(file.pull_request_id);
        }
    }
    let mut pairs: BTreeMap<(u64, u64), BTreeSet<&str>> = BTreeMap::new();
    for (path, ids) in by_path.values() {
        for &a in ids {
            for &b in ids.range(a + 1..) {
                pairs.entry((a, b)).or_default().insert(path);
            }
        }
    }
    let side = |id: u64| {
        let mut json = pulls.get(&id).map(|pull| reference(pull)).unwrap_or_default();
        json["issues"] = json!(named(work, id));
        json
    };
    let mut found: Vec<_> = pairs
        .into_iter()
        .filter(|((a, b), _)| families(work, *a).is_disjoint(&families(work, *b)))
        .collect();
    found.sort_by_key(|(_, shared)| std::cmp::Reverse(shared.len()));
    found
        .into_iter()
        .map(|((a, b), shared)| {
            json!({
                "a": side(a),
                "b": side(b),
                "files": shared.iter().take(FILES_NAMED).collect::<Vec<_>>(),
                "count": shared.len(),
            })
        })
        .collect()
}
