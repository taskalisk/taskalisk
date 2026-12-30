//! A [`Forge`] that reads GitHub through the `gh` command line (decision
//! 0001, section 2).
//!
//! Every read runs `gh` with an argument vector, never a shell string; the
//! program defaults to `gh` on `PATH`. The planner uses the REST issue list
//! and bounded GraphQL batches for issue metadata and trusted edit histories.
//! A missing or redirected metadata result is verified with REST. Body
//! batches contain only author-admitted issues (threat model C15). The forge
//! also reads PR closing references, collaborator permissions, and CODEOWNERS.
//!
//! The forge fails closed. A read that fails, answers in the wrong shape, or
//! fills its list limit is a [`GhError`], never an empty answer: the slot is
//! answered unavailable with the error as its reason, so a run that needs it
//! is incomplete (profile rule F1, exit 2), and the error is kept for the
//! run's report ([`GhForge::failures`]). HTTP 404 means "none" only where the
//! Python compiler reads it so: a collaborator permission (not a
//! collaborator), a CODEOWNERS path (try the next), and an issue (it
//! resolves to nothing the planner can see, profile rule D10).
//!
//! After an issue answers 404, and only then, the forge looks up its owner
//! (`users/<owner>`), then its repository (`repos/<owner>/<repo>`), and
//! records the part not found beside the slot (bundle rule OB17, profile
//! rules D11 to D13): `owner`, `repository`, or else `number`. GitHub
//! answers a private repository the token cannot see as one that does not
//! exist, so it is recorded as `repository`. Each owner and repository is
//! looked up once per run. A follow-up that fails other than with 404
//! records no cause and is a [`GhError`] like any other failed read.
//!
//! Each slot is read once: a second lookup answers what the first observed,
//! and [`GhForge::observations`] is the recording of every slot read, which
//! the core's [`issue_dag_core::RecordedForge`] replays.
//!
//! It is also the forge write port ([`issue_dag_core::ForgeWrite`],
//! flyingrobots/taskalisk#1): the account it writes as (`gh api user`) and
//! one `gh api -X PATCH` that replaces an issue body, the JSON body on
//! standard input. A write that fails is a [`WriteFailure`], never retried.
//! A write is never cached: a second forge reads the issue afresh, which is
//! how the final reread before a write is made.

mod alias_effects;
mod comments;
pub mod create_inventory;
mod error;
mod gate;
mod lifecycle_history;
mod lifecycle_issues;
mod read;
mod repository_aliases;
mod review_audit;
mod run;
mod write;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};

use issue_dag_core::{
    Body, CodeownersFile, Forge, Issue, IssueRef, Lookup, NotFound, Observations, Observed,
    PullRequest, Repo,
};

pub use alias_effects::{
    AliasEffectCheck, AliasEffectError, AliasEffectKind, AliasEffectSettings, LiveAliasEditError,
    PreparedAliasEdit,
};
pub use comments::IssueComment;
pub use create_inventory::{classify_gh_error, collect_create_inventory};
pub use error::GhError;
pub use gate::{
    CheckKind, CheckState, GATE_COMMENT_CAP, GATE_PAGE, GateComment, HeadCheck, PullRequestGate,
};
pub use lifecycle_history::{LifecyclePull, LifecyclePullPage, parse_lifecycle_pull_page};
pub use lifecycle_issues::{LifecycleIssue, LifecycleIssuePage, parse_lifecycle_issue_page};
use read::Label;
pub use read::{CODEOWNERS_PATHS, EDIT_HISTORY_QUERY};
pub use repository_aliases::{LiveAliasError, LiveAliasPlan};
pub use review_audit::{
    AUDIT_PAGE, AuditComment, AuditReview, AuditThread, ClosedPullRequest, ClosedPullRequestPage,
    Listed, parse_closed_pull_request_page,
};
pub use run::{Refusal, Runner};
pub use write::WriteFailure;

/// What the reads returned only to be shown, never to plan from.
///
/// The title and web URL of each issue read, under the reference read,
/// kept from the answers the forge already has, so showing them costs no
/// query.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    /// The title of each issue read, as GitHub returned it.
    pub titles: BTreeMap<IssueRef, String>,
    /// The web URL (`html_url`) of each issue read.
    pub urls: BTreeMap<IssueRef, String>,
    /// The URL of each open pull request of the home repository, by
    /// number, as `gh pr list` gave it. Never in the observations, so the
    /// bundle and the corpus digest do not change.
    pub pull_request_urls: BTreeMap<u64, String>,
    /// The observed URL of a pull request in an additional repository.
    pub remote_pull_request_urls: BTreeMap<Repo, BTreeMap<u64, String>>,
}

impl Shown {
    fn keep(&mut self, reference: &IssueRef, label: Label) {
        if let Some(title) = label.title {
            self.titles.insert(reference.clone(), title);
        }
        if let Some(url) = label.url {
            self.urls.insert(reference.clone(), url);
        }
    }
}

/// The repository `gh` resolves from `dir` (`gh repo view`).
///
/// It runs `program` with `env` on top of this process's environment, as
/// [`GhForge`] runs it, and answers the home repository of a run on
/// `--repo dir`, found before a forge for it exists.
///
/// # Errors
///
/// A [`GhError`] when `gh` fails or does not answer `owner/name`.
pub fn repository_of(
    program: impl AsRef<OsStr>,
    env: &[(OsString, OsString)],
    dir: &Path,
) -> Result<Repo, GhError> {
    read::repository(&Runner {
        program: program.as_ref().to_owned(),
        env: env.to_vec(),
        dir: Some(dir.to_owned()),
    })
}

/// The bounds a read refuses to pass. A list that fills its limit may be
/// truncated, and is an error (threat model C15).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The open issues of the home repository, pull requests excluded.
    pub issues: usize,
    /// The open pull requests of the home repository (`gh pr list --limit`).
    pub pull_requests: usize,
    /// The pages of 100 edits of one body's edit history.
    pub edit_history_pages: usize,
}

impl Default for Limits {
    /// The Python compiler's: `GH_ISSUE_LIST_LIMIT`, `GH_PR_LIST_LIMIT` and
    /// `EDIT_HISTORY_MAX_PAGES`.
    fn default() -> Self {
        Self {
            issues: 1000,
            pull_requests: 500,
            edit_history_pages: 1000,
        }
    }
}

/// The forge of a home repository, read through `gh`.
#[derive(Debug)]
pub struct GhForge {
    home: Repo,
    required_home_id: Option<NonZeroU64>,
    runner: Runner,
    limits: Limits,
    read: RefCell<Observations>,
    failures: RefCell<Vec<GhError>>,
    shown: RefCell<Shown>,
    /// Whether each owner, by login, was found: looked up once per run,
    /// `None` when the lookup failed.
    owners: RefCell<BTreeMap<String, Option<bool>>>,
    /// Whether each repository was found, as [`GhForge::owners`].
    repositories: RefCell<BTreeMap<Repo, Option<bool>>>,
}

/// GitHub's native outgoing relationship lists for one issue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueRelationships {
    /// Prerequisites that GitHub lists for the issue.
    pub blocked_by: std::collections::BTreeSet<IssueRef>,
    /// GitHub sub-issues of the issue.
    pub sub_issues: std::collections::BTreeSet<IssueRef>,
}

/// GitHub's identity for a repository at the time of a metadata read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepositoryIdentity {
    /// The address returned by GitHub, which can differ after a transfer.
    pub canonical: Repo,
    /// GitHub's numeric repository identity.
    pub id: NonZeroU64,
}

impl GhForge {
    /// Attach the exact Git observations collected by the lifecycle planner.
    pub fn record_local_work(&self, work: Observed<issue_dag_core::lifecycle_audit::LocalWork>) {
        self.read.borrow_mut().lifecycle_local = Some(work);
    }

    /// Look up repository metadata at an already authorized address.
    ///
    /// A response hidden by GitHub as HTTP 404 is `None`. Callers cannot
    /// infer whether the address is free or merely inaccessible.
    ///
    /// # Errors
    /// Returns the adapter error for a malformed or unavailable observation.
    pub fn repository_identity(&self, repo: &Repo) -> Result<Option<RepositoryIdentity>, GhError> {
        read::repository_identity(&self.runner, repo)
    }

    /// Reads both native relationship lists without changing either side.
    ///
    /// # Errors
    /// Returns the adapter error if either list is unavailable or incomplete.
    pub fn relationships(&self, issue: &IssueRef) -> Result<IssueRelationships, GhError> {
        Ok(IssueRelationships {
            blocked_by: read::issue_relationships(
                &self.runner,
                issue,
                "dependencies/blocked_by",
                self.limits,
            )?,
            sub_issues: read::issue_relationships(&self.runner, issue, "sub_issues", self.limits)?,
        })
    }

    /// A forge for the home repository `home`, running `gh` from `PATH`
    /// with the default [`Limits`].
    #[must_use]
    pub fn new(home: Repo) -> Self {
        Self {
            home,
            required_home_id: None,
            runner: Runner {
                program: OsString::from("gh"),
                env: Vec::new(),
                dir: None,
            },
            limits: Limits::default(),
            read: RefCell::new(Observations::default()),
            failures: RefCell::new(Vec::new()),
            shown: RefCell::new(Shown::default()),
            owners: RefCell::new(BTreeMap::new()),
            repositories: RefCell::new(BTreeMap::new()),
        }
    }

    /// Runs `gh` in `dir`, as the Python compiler runs it in `--repo`, so
    /// that `gh` sees that repository's host and remotes.
    #[must_use]
    pub fn current_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.runner.dir = Some(dir.into());
        self
    }

    /// The repository `gh` resolves from `dir` (`gh repo view --json
    /// nameWithOwner`): the home repository of a run on `--repo dir`. Run
    /// with this forge's program and environment, before a forge for that
    /// home exists.
    ///
    /// # Errors
    ///
    /// A [`GhError`] when `gh` fails or does not answer `owner/name`.
    pub fn repository_of(&self, dir: &Path) -> Result<Repo, GhError> {
        repository_of(&self.runner.program, &self.runner.env, dir)
    }

    /// Observe the current home main commit if its checks and combined status are green.
    ///
    /// # Errors
    /// Refuses failed or malformed GitHub reads, including incomplete check pages.
    pub fn green_main(&self) -> Result<Option<String>, GhError> {
        read::green_main(&self.runner, &self.home)
    }

    /// The merge-gate inputs of pull request `number` of the home
    /// repository, all of one head (flyingrobots/taskalisk#256). Makes no
    /// write and records no observation.
    ///
    /// # Errors
    /// Refuses a failed or malformed read, a list longer than its page
    /// ([`GATE_PAGE`]), and checks that belong to another commit than the
    /// head.
    pub fn pull_request_gate(&self, number: u64) -> Result<PullRequestGate, GhError> {
        gate::pull_request_gate(&self.runner, &self.home, number)
    }

    /// The current head SHA of pull request `number` of the home
    /// repository, read on its own to see whether it moved.
    ///
    /// # Errors
    /// Refuses a failed or malformed read.
    pub fn pull_request_head(&self, number: u64) -> Result<String, GhError> {
        gate::pull_request_head(&self.runner, &self.home, number)
    }

    /// One page of the home repository's closed and merged pull requests,
    /// after the cursor `after`, for the review audit
    /// (flyingrobots/taskalisk#316). Makes no write and records no
    /// observation.
    ///
    /// # Errors
    /// Refuses a failed read and a response that is not the query's shape.
    pub fn closed_pull_request_page(
        &self,
        after: Option<&str>,
    ) -> Result<ClosedPullRequestPage, GhError> {
        review_audit::closed_pull_request_page(&self.runner, &self.home, after)
    }

    /// The permission of `login` on the home repository, `None` when it is
    /// not a collaborator. Not cached and not recorded.
    ///
    /// # Errors
    /// Refuses a login that is not a GitHub login and a failed read.
    pub fn collaborator_permission(&self, login: &str) -> Result<Option<String>, GhError> {
        read::permission(&self.runner, &self.home, login)
    }

    /// The title and URL of every issue read so far, to be shown: never an
    /// input to a plan. Makes no query.
    #[must_use]
    pub fn shown(&self) -> Shown {
        self.shown.borrow().clone()
    }

    /// Runs `program` in place of `gh`: a name looked up on `PATH`, or a path.
    #[must_use]
    pub fn program(mut self, program: impl AsRef<OsStr>) -> Self {
        program.as_ref().clone_into(&mut self.runner.program);
        self
    }

    /// Gives `gh` the variable `key` with `value`, on top of this process's
    /// environment. A `PATH` given here is also where `gh` is looked up.
    ///
    /// `gh` always runs without `GH_FORCE_TTY`, `CLICOLOR_FORCE`, `GH_DEBUG`
    /// and `DEBUG`, and with `GH_PROMPT_DISABLED=1`, `NO_COLOR=1`,
    /// `GH_NO_UPDATE_NOTIFIER=1` and `GH_PAGER=cat`; a variable given here
    /// cannot change those.
    #[must_use]
    pub fn env(mut self, key: impl AsRef<OsStr>, value: impl AsRef<OsStr>) -> Self {
        self.runner
            .env
            .push((key.as_ref().to_owned(), value.as_ref().to_owned()));
        self
    }

    /// Reads with `limits` in place of the defaults.
    #[must_use]
    pub const fn limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// Every read that failed, in order. Not empty means the run that read
    /// through this forge exits with [`GhError::EXIT_STATUS`].
    #[must_use]
    pub fn failures(&self) -> Vec<GhError> {
        self.failures.borrow().clone()
    }

    /// Every slot read so far, as recorded observations (bundle section 2).
    #[must_use]
    pub fn observations(&self) -> Observations {
        self.read.borrow().clone()
    }

    // In the lifecycle profile, an unreadable PR inventory is an observed
    // gap. Its exact reason is retained and branch work remains withheld.
    fn settle_pull_inventory(
        &self,
        read: Result<Vec<PullRequest>, GhError>,
    ) -> Observed<Vec<PullRequest>> {
        if self.read.borrow().lifecycle_local.is_some() {
            read.map_or_else(
                |error| Observed::Unavailable(error.to_string()),
                Observed::Value,
            )
        } else {
            self.settle(read)
        }
    }

    /// The slot of a read: its value, or unavailable with the failure kept.
    fn settle<T>(&self, result: Result<T, GhError>) -> Observed<T> {
        match result {
            Ok(value) => Observed::Value(value),
            Err(error) => {
                let why = error.to_string();
                self.failures.borrow_mut().push(error);
                Observed::Unavailable(why)
            }
        }
    }

    /// Which part of `reference` was not found, after its issue lookup
    /// answered HTTP 404 (profile rules D11 to D13): the owner
    /// (`users/<owner>`), else the repository (`repos/<owner>/<repo>`), else
    /// the number. `None` when a lookup it needed failed: the failure is
    /// recorded and no part is guessed (fail closed).
    fn part_not_found(&self, reference: &IssueRef) -> Option<NotFound> {
        let owner = reference.owner();
        if !self.found(&self.owners, owner.to_owned(), || {
            read::owner_found(&self.runner, owner)
        })? {
            return Some(NotFound::Owner);
        }
        let repo = Repo::of(reference);
        if !self.found(&self.repositories, repo.clone(), || {
            read::repository_found(&self.runner, &repo)
        })? {
            return Some(NotFound::Repository);
        }
        Some(NotFound::Number)
    }

    /// Whether `key` was found, read once per run and cached, a failed
    /// lookup included: `None` when it failed, which is recorded once.
    fn found<K: Ord>(
        &self,
        cache: &RefCell<BTreeMap<K, Option<bool>>>,
        key: K,
        lookup: impl FnOnce() -> Result<bool, GhError>,
    ) -> Option<bool> {
        let cached = cache.borrow().get(&key).copied();
        if let Some(found) = cached {
            return found;
        }
        let found = match lookup() {
            Ok(found) => Some(found),
            Err(error) => {
                self.failures.borrow_mut().push(error);
                None
            }
        };
        cache.borrow_mut().insert(key, found);
        found
    }
}

impl Forge for GhForge {
    fn lifecycle_local(&self) -> Lookup<issue_dag_core::lifecycle_audit::LocalWork> {
        self.read.borrow().lifecycle_local.clone().ok_or_else(|| {
            issue_dag_core::Missing::at(&["lifecycle_local"], "the local work inventory".into())
        })
    }

    fn home_open_issues(&self) -> Lookup<Vec<IssueRef>> {
        let cached = self.read.borrow().home_open_issues.clone();
        if let Some(slot) = cached {
            return Ok(slot);
        }
        let listed = self
            .bound_home_read(|| {
                let issues = read::home_open_issues(&self.runner, &self.home, self.limits)?;
                if self.required_home_id.is_some()
                    && issues
                        .iter()
                        .any(|(listed, issue, _)| listed != &issue.address)
                {
                    return Err(GhError::invalid(
                        "verified repository issue inventory",
                        "the issue inventory includes a row outside the verified home",
                    ));
                }
                Ok(issues)
            })
            .map(|listed| {
                // Each listed issue is read: its own lookup makes no query.
                let mut read = self.read.borrow_mut();
                let mut shown = self.shown.borrow_mut();
                listed
                    .into_iter()
                    .map(|(reference, issue, label)| {
                        if let std::collections::btree_map::Entry::Vacant(slot) =
                            read.issues.entry(reference.clone())
                        {
                            slot.insert(Observed::Value(issue));
                            shown.keep(&reference, label);
                        }
                        reference
                    })
                    .collect()
            });
        let slot = self.settle(listed);
        self.read.borrow_mut().home_open_issues = Some(slot.clone());
        Ok(slot)
    }

    fn home_open_pull_requests(&self) -> Lookup<Vec<PullRequest>> {
        let cached = self.read.borrow().home_open_pull_requests.clone();
        let slot = cached.unwrap_or_else(|| {
            let read = self
                .bound_home_read(|| {
                    self.required_home_id.map_or_else(
                        || read::open_pull_requests(&self.runner, &self.home, self.limits),
                        |id| {
                            read::bound_open_pull_requests(
                                &self.runner,
                                &self.home,
                                self.limits,
                                id,
                                || self.recheck_home(id),
                            )
                        },
                    )
                })
                .map(|pulls| {
                    let mut shown = self.shown.borrow_mut();
                    pulls
                        .into_iter()
                        .map(|(pull, url)| {
                            if let Some(url) = url {
                                shown.pull_request_urls.insert(pull.number, url);
                            }
                            pull
                        })
                        .collect()
                });
            self.settle_pull_inventory(read)
        });
        self.read.borrow_mut().home_open_pull_requests = Some(slot.clone());
        Ok(slot)
    }

    fn repository_open_pull_requests(&self, repo: &Repo) -> Lookup<Vec<PullRequest>> {
        if let Some(failure) = self.alias_read_failure() {
            return Ok(Observed::Unavailable(failure.to_string()));
        }
        let cached = self
            .read
            .borrow()
            .repository_open_pull_requests
            .get(repo)
            .cloned();
        if let Some(slot) = cached {
            return Ok(slot);
        }
        let read = read::open_pull_requests(&self.runner, repo, self.limits).map(|pulls| {
            let mut shown = self.shown.borrow_mut();
            pulls
                .into_iter()
                .map(|(pull, url)| {
                    if let Some(url) = url {
                        shown
                            .remote_pull_request_urls
                            .entry(repo.clone())
                            .or_default()
                            .insert(pull.number, url);
                    }
                    pull
                })
                .collect()
        });
        let slot = self.settle_pull_inventory(read);
        self.read
            .borrow_mut()
            .repository_open_pull_requests
            .insert(repo.clone(), slot.clone());
        Ok(slot)
    }

    fn prepare_issues(&self, references: &[IssueRef]) {
        let pending: Vec<_> = {
            let observations = self.read.borrow();
            references
                .iter()
                .filter(|reference| !observations.issues.contains_key(*reference))
                .cloned()
                .collect()
        };
        for chunk in pending
            .chunks(read::DISCOVERY_BATCH_SIZE)
            .take_while(|_| self.alias_read_failure().is_none())
        {
            match read::issue_metadata(&self.runner, chunk) {
                Ok(rows) => {
                    for (reference, row) in chunk.iter().zip(rows) {
                        let slot = match row {
                            Ok(Some((issue, label))) => {
                                self.shown.borrow_mut().keep(reference, label);
                                Observed::Value(issue)
                            }
                            Ok(None) => {
                                let _ = self.issue(reference);
                                continue;
                            }
                            Err(error) => self.settle(Err(error)),
                        };
                        self.read
                            .borrow_mut()
                            .issues
                            .insert(reference.clone(), slot);
                    }
                }
                Err(error) => {
                    let slot = self.settle(Err(error));
                    let mut observations = self.read.borrow_mut();
                    observations
                        .issues
                        .extend(chunk.iter().map(|r| (r.clone(), slot.clone())));
                }
            }
        }
    }

    fn prepare_bodies(&self, references: &[IssueRef]) {
        let pending: Vec<_> = {
            let observations = self.read.borrow();
            references
                .iter()
                .filter(|reference| !observations.bodies.contains_key(*reference))
                .cloned()
                .collect()
        };
        for chunk in pending
            .chunks(read::DISCOVERY_BATCH_SIZE)
            .take_while(|_| self.alias_read_failure().is_none())
        {
            let results = read::edit_histories(&self.runner, chunk, self.limits);
            let mut reported = Vec::new();
            for (reference, result) in chunk.iter().zip(results) {
                let slot = if let Err(error) = &result
                    && reported.contains(error)
                {
                    Observed::Unavailable(error.to_string())
                } else {
                    if let Err(error) = &result {
                        reported.push(error.clone());
                    }
                    self.settle(result)
                };
                self.read
                    .borrow_mut()
                    .bodies
                    .insert(reference.clone(), slot);
            }
        }
    }

    /// The REST issue alone; its body is [`Forge::body`]'s read.
    fn issue(&self, reference: &IssueRef) -> Lookup<Issue> {
        if let Some(failure) = self.alias_read_failure() {
            return Ok(Observed::Unavailable(failure.to_string()));
        }
        let cached = self.read.borrow().issues.get(reference).cloned();
        let slot = cached.unwrap_or_else(|| {
            let slot = match read::issue(&self.runner, reference) {
                Ok(Observed::Value((issue, label))) => {
                    self.shown.borrow_mut().keep(reference, label);
                    Observed::Value(issue)
                }
                // HTTP 404: record which part was not found, when the
                // follow-up lookups tell (OB17).
                Ok(Observed::Unavailable(why)) => {
                    if let Some(cause) = self.part_not_found(reference) {
                        self.read
                            .borrow_mut()
                            .not_found
                            .insert(reference.clone(), cause);
                    }
                    Observed::Unavailable(why)
                }
                Err(error) => self.settle(Err(error)),
            };
            self.read
                .borrow_mut()
                .issues
                .insert(reference.clone(), slot.clone());
            slot
        });
        Ok(slot)
    }

    /// The cause [`Forge::issue`] recorded beside an unavailable slot (OB17);
    /// makes no query.
    fn not_found(&self, reference: &IssueRef) -> Option<NotFound> {
        self.read.borrow().not_found.get(reference).copied()
    }

    /// The edit-history query, run only when the body is asked for, once;
    /// the body is recorded in [`Observations::bodies`].
    ///
    /// Ask for it only after the issue's author is admitted: asking for a
    /// stranger's body spends the query threat model C15 saves. The planner
    /// is the only caller.
    fn body(&self, reference: &IssueRef) -> Lookup<Body> {
        let issue = match self.issue(reference)? {
            Observed::Value(issue) => issue,
            Observed::Unavailable(why) => return Ok(Observed::Unavailable(why)),
        };
        let cached = self.read.borrow().bodies.get(reference).cloned();
        if let Some(slot) = cached {
            return Ok(slot);
        }
        let slot = read::body_not_read(reference, &issue).map_or_else(
            || self.settle(read::edit_history(&self.runner, reference, self.limits)),
            Observed::Unavailable,
        );
        self.read
            .borrow_mut()
            .bodies
            .insert(reference.clone(), slot.clone());
        Ok(slot)
    }

    fn permission(&self, repo: &Repo, login: &str) -> Lookup<Option<String>> {
        if let Some(failure) = self.alias_read_failure() {
            return Ok(Observed::Unavailable(failure.to_string()));
        }
        let cached = self
            .read
            .borrow()
            .permissions
            .get(repo)
            .and_then(|table| table.get(login))
            .cloned();
        let slot =
            cached.unwrap_or_else(|| self.settle(read::permission(&self.runner, repo, login)));
        self.read
            .borrow_mut()
            .permissions
            .entry(repo.clone())
            .or_default()
            .insert(login.to_owned(), slot.clone());
        Ok(slot)
    }

    fn codeowners(&self, repo: &Repo) -> Lookup<Option<CodeownersFile>> {
        if let Some(failure) = self.alias_read_failure() {
            return Ok(Observed::Unavailable(failure.to_string()));
        }
        let cached = self
            .read
            .borrow()
            .codeowners
            .as_ref()
            .and_then(|files| files.get(repo))
            .cloned();
        let slot = cached.unwrap_or_else(|| self.settle(read::codeowners(&self.runner, repo)));
        self.read
            .borrow_mut()
            .codeowners
            .get_or_insert_default()
            .insert(repo.clone(), slot.clone());
        Ok(slot)
    }
}
