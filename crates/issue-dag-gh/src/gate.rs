//! The merge-gate read of one pull request (flyingrobots/taskalisk#256):
//! its head, author, state, mergeability, review requests and review
//! threads in one GraphQL query; its comments page by page; the checks of
//! its head commit, read by SHA; then the checks its base branch requires.
//!
//! Every list is bounded and fails closed: a list GitHub says is longer
//! than the pages read is a [`GhError`], never a shorter answer (threat
//! model C15). The checks must be those of the head the pull request
//! reports. They are read by SHA rather than from the pull request's commit
//! list, which GitHub caps at 250 commits.

use std::collections::BTreeSet;

use issue_dag_core::Repo;
use serde_json::Value;

use crate::error::GhError;
use crate::read::{args, graphql_errors, json, required_checks};
use crate::run::Runner;

/// The page size of each list the gate reads.
pub const GATE_PAGE: usize = 100;

/// The most comments the gate reads: ten pages. A pull request with more
/// fails closed.
pub const GATE_COMMENT_CAP: usize = 1000;

const QUERY: &str = "query TaskaliskMergeGate($owner:String!,$name:String!,$number:Int!){repository(owner:$owner,name:$name){pullRequest(number:$number){number author{login __typename} state isDraft isCrossRepository headRefOid baseRefName baseRefOid potentialMergeCommit{oid} mergeCommit{oid} mergeable reviewRequests{totalCount} reviewThreads(first:100){totalCount nodes{isResolved}}}}}";

const COMMENTS_QUERY: &str = "query TaskaliskMergeGateComments($owner:String!,$name:String!,$number:Int!,$after:String){repository(owner:$owner,name:$name){pullRequest(number:$number){comments(first:100,after:$after){totalCount pageInfo{hasNextPage endCursor} nodes{author{login __typename} body isMinimized lastEditedAt}}}}}";

const CHECKS_QUERY: &str = "query TaskaliskMergeGateChecks($owner:String!,$name:String!,$oid:GitObjectID!){repository(owner:$owner,name:$name){object(oid:$oid){... on Commit{oid statusCheckRollup{contexts(first:100){totalCount nodes{__typename ... on CheckRun{name status conclusion startedAt completedAt checkSuite{app{databaseId}}} ... on StatusContext{context state createdAt}}}}}}}}";

const HEAD_QUERY: &str = "query TaskaliskMergeGateHead($owner:String!,$name:String!,$number:Int!){repository(owner:$owner,name:$name){pullRequest(number:$number){headRefOid}}}";

/// A pull request comment as the gate reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GateComment {
    /// The author's login, `None` for a deleted account. A bot's login is
    /// written `name[bot]`, never the bare name a person could hold.
    pub author: Option<String>,
    /// Whether the author is a bot (a GitHub App or integration).
    pub bot: bool,
    /// The comment's body, as GitHub returned it.
    pub body: String,
    /// Whether the comment is hidden (minimized).
    pub hidden: bool,
    /// Whether the comment was edited after it was posted.
    pub edited: bool,
}

/// What kind of report a check of the head is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CheckKind {
    /// A check run, published by an app.
    CheckRun,
    /// A commit status context.
    Status,
}

/// Where a check of the head stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CheckState {
    /// Completed with success, or neutral or skipped, which GitHub counts
    /// as passing a required check.
    Passed,
    /// Not completed yet: queued, in progress, waiting, pending or
    /// expected, or completed as `ACTION_REQUIRED`, which waits for someone
    /// to act.
    Pending,
    /// Completed with any other conclusion, or a failed or errored status.
    Failed,
}

/// One run of a check reported for the head commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeadCheck {
    /// The check run's name or the status context.
    pub name: String,
    /// The app that published a check run, when GitHub names it.
    pub app: Option<u64>,
    /// A check run or a status context.
    pub kind: CheckKind,
    /// Where it stands.
    pub state: CheckState,
    /// When the run started (a status: when it was created), as GitHub's
    /// ISO 8601 UTC text; `None` for a run that has not started.
    pub at: Option<String>,
}

/// The merge-gate inputs of one pull request, as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequestGate {
    /// The head commit SHA every other input belongs to.
    pub head: String,
    /// The pull request's author, as [`GateComment::author`] writes it.
    pub author: Option<String>,
    /// The base branch.
    pub base: String,
    /// The base branch commit SHA (`baseRefOid`), when GitHub reports one.
    pub base_sha: Option<String>,
    /// The integration candidate commit SHA (`potentialMergeCommit.oid` while
    /// open, falling back to `mergeCommit.oid` once merged), when GitHub has
    /// computed one.
    pub integration_sha: Option<String>,
    /// `OPEN`, `CLOSED` or `MERGED`.
    pub state: String,
    /// Whether the pull request is a draft.
    pub draft: bool,
    /// Whether the head is in another repository, such as a fork.
    pub cross_repository: bool,
    /// `MERGEABLE`, `CONFLICTING` or `UNKNOWN`.
    pub mergeable: String,
    /// The open review requests.
    pub open_review_requests: u64,
    /// The review threads not resolved.
    pub unresolved_threads: u64,
    /// The comments, oldest first.
    pub comments: Vec<GateComment>,
    /// Every run of every check of the head commit, as GitHub lists them;
    /// empty when no run reported one.
    pub checks: Vec<HeadCheck>,
    /// The checks the base branch requires, each with the app that must
    /// publish it when one is named.
    pub required: BTreeSet<(String, Option<u64>)>,
}

pub fn query_args(query: &str, repo: &Repo, extra: &[String]) -> Vec<String> {
    let mut argv = args(&[
        "api",
        "graphql",
        "-f",
        &format!("query={query}"),
        "-f",
        &format!("owner={}", repo.owner()),
        "-f",
        &format!("name={}", repo.name()),
    ]);
    argv.extend(extra.iter().cloned());
    argv
}

fn number_arg(number: u64) -> Vec<String> {
    args(&["-F", &format!("number={number}")])
}

pub fn is_sha(text: &str) -> bool {
    text.len() == 40
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn read(runner: &Runner, source: &str, argv: &[String]) -> Result<Value, GhError> {
    let data = json(source, &runner.run_strict(source, argv)?)?;
    if !graphql_errors(source, &data)?.is_empty() {
        return Err(GhError::invalid(source, "the query returned errors"));
    }
    Ok(data)
}

fn pull_request<'v>(source: &str, data: &'v Value) -> Result<&'v Value, GhError> {
    data.pointer("/data/repository/pullRequest")
        .filter(|pull| pull.is_object())
        .ok_or_else(|| GhError::invalid(source, "the pull request was not found"))
}

fn head_of(source: &str, pull: &Value) -> Result<String, GhError> {
    pull["headRefOid"]
        .as_str()
        .filter(|sha| is_sha(sha))
        .map(str::to_owned)
        .ok_or_else(|| GhError::invalid(source, "the pull request has no readable head SHA"))
}

fn optional_sha(value: &Value) -> Option<String> {
    value.as_str().filter(|sha| is_sha(sha)).map(str::to_owned)
}

fn total(source: &str, connection: &Value, what: &str) -> Result<u64, GhError> {
    connection["totalCount"]
        .as_u64()
        .ok_or_else(|| GhError::invalid(source, format!("{what} has no total count")))
}

pub fn nodes<'v>(source: &str, connection: &'v Value, what: &str) -> Result<&'v [Value], GhError> {
    connection["nodes"]
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| GhError::invalid(source, format!("{what} has no node list")))
}

/// The nodes of a one-page connection, refused when GitHub counts more
/// than it returned.
pub fn complete<'v>(
    source: &str,
    connection: &'v Value,
    what: &str,
) -> Result<&'v [Value], GhError> {
    let listed = nodes(source, connection, what)?;
    let count = total(source, connection, what)?;
    match u64::try_from(listed.len()).ok() {
        Some(n) if n == count => {}
        Some(n) if n < count => {
            return Err(GhError::ListLimitReached {
                source: source.to_owned(),
                limit: GATE_PAGE,
            });
        }
        _ => {
            return Err(GhError::invalid(
                source,
                format!("{what} lists {} of {count}", listed.len()),
            ));
        }
    }
    Ok(listed)
}

pub fn text<'v>(source: &str, value: &'v Value, what: &str) -> Result<&'v str, GhError> {
    value
        .as_str()
        .ok_or_else(|| GhError::invalid(source, format!("{what} is not a string")))
}

pub fn optional_text(source: &str, value: &Value, what: &str) -> Result<Option<String>, GhError> {
    match value {
        Value::Null => Ok(None),
        Value::String(text) => Ok(Some(text.clone())),
        _ => Err(GhError::invalid(source, format!("{what} is not a string"))),
    }
}

/// An actor's login, a bot's written `name[bot]`, and whether it is a bot;
/// `None` for a deleted account.
pub fn actor(source: &str, actor: &Value, what: &str) -> Result<(Option<String>, bool), GhError> {
    if actor.is_null() {
        return Ok((None, false));
    }
    let login = text(source, &actor["login"], what)?;
    let bot = text(source, &actor["__typename"], what)? == "Bot";
    let login = if bot && !login.ends_with("[bot]") {
        format!("{login}[bot]")
    } else {
        login.to_owned()
    };
    Ok((Some(login), bot))
}

fn comment(source: &str, node: &Value) -> Result<GateComment, GhError> {
    let body = text(source, &node["body"], "a comment body")?.to_owned();
    let (author, bot) = actor(source, &node["author"], "a comment author")?;
    let hidden = node["isMinimized"]
        .as_bool()
        .ok_or_else(|| GhError::invalid(source, "a comment has no minimized flag"))?;
    let edited = optional_text(source, &node["lastEditedAt"], "a comment's edit time")?.is_some();
    Ok(GateComment {
        author,
        bot,
        body,
        hidden,
        edited,
    })
}

fn check(source: &str, node: &Value) -> Result<HeadCheck, GhError> {
    match node["__typename"].as_str() {
        Some("CheckRun") => {
            let name = text(source, &node["name"], "a check run name")?.to_owned();
            let state = match (node["status"].as_str(), node["conclusion"].as_str()) {
                (Some("COMPLETED"), Some("SUCCESS" | "NEUTRAL" | "SKIPPED")) => CheckState::Passed,
                (Some("COMPLETED"), Some("ACTION_REQUIRED")) => CheckState::Pending,
                (Some("COMPLETED"), Some(_)) => CheckState::Failed,
                (Some("COMPLETED"), None) => {
                    return Err(GhError::invalid(
                        source,
                        "a completed check run has no conclusion",
                    ));
                }
                (Some(_), _) => CheckState::Pending,
                (None, _) => return Err(GhError::invalid(source, "a check run has no status")),
            };
            let app = match &node["checkSuite"]["app"] {
                Value::Null => None,
                app => Some(app["databaseId"].as_u64().ok_or_else(|| {
                    GhError::invalid(source, "a check run's app has no database ID")
                })?),
            };
            Ok(HeadCheck {
                name,
                app,
                kind: CheckKind::CheckRun,
                state,
                at: optional_text(source, &node["startedAt"], "a check run's start")?,
            })
        }
        Some("StatusContext") => {
            let name = text(source, &node["context"], "a status context")?.to_owned();
            let state = match node["state"].as_str() {
                Some("SUCCESS") => CheckState::Passed,
                Some("PENDING" | "EXPECTED") => CheckState::Pending,
                Some("FAILURE" | "ERROR") => CheckState::Failed,
                _ => {
                    return Err(GhError::invalid(
                        source,
                        "a status context has an unknown state",
                    ));
                }
            };
            Ok(HeadCheck {
                name,
                app: None,
                kind: CheckKind::Status,
                state,
                at: optional_text(source, &node["createdAt"], "a status's creation")?,
            })
        }
        _ => Err(GhError::invalid(
            source,
            "a check of the head is of an unknown kind",
        )),
    }
}

/// Every comment, page by page, up to [`GATE_COMMENT_CAP`].
fn comments(runner: &Runner, repo: &Repo, number: u64) -> Result<Vec<GateComment>, GhError> {
    let source = format!("gh api graphql (comments of {repo}#{number})");
    let source = source.as_str();
    let mut read_so_far = Vec::new();
    let mut after: Option<String> = None;
    let mut count = None;
    loop {
        let mut extra = number_arg(number);
        if let Some(cursor) = &after {
            extra.extend(args(&["-f", &format!("after={cursor}")]));
        }
        let data = read(runner, source, &query_args(COMMENTS_QUERY, repo, &extra))?;
        let connection = &pull_request(source, &data)?["comments"];
        let page_total = total(source, connection, "the comments")?;
        if usize::try_from(page_total).map_or(true, |n| n > GATE_COMMENT_CAP) {
            return Err(GhError::ListLimitReached {
                source: source.to_owned(),
                limit: GATE_COMMENT_CAP,
            });
        }
        if count.replace(page_total).is_some_and(|c| c != page_total) {
            return Err(GhError::invalid(
                source,
                "the comment count changed during the read",
            ));
        }
        for node in nodes(source, connection, "the comments")? {
            read_so_far.push(comment(source, node)?);
        }
        let more = connection["pageInfo"]["hasNextPage"]
            .as_bool()
            .ok_or_else(|| GhError::invalid(source, "the comments have no page information"))?;
        if !more {
            break;
        }
        let cursor = connection["pageInfo"]["endCursor"]
            .as_str()
            .filter(|cursor| !cursor.is_empty() && after.as_deref() != Some(*cursor))
            .ok_or_else(|| GhError::invalid(source, "the comments have no next cursor"))?;
        if read_so_far.len() >= GATE_COMMENT_CAP {
            return Err(GhError::ListLimitReached {
                source: source.to_owned(),
                limit: GATE_COMMENT_CAP,
            });
        }
        after = Some(cursor.to_owned());
    }
    if u64::try_from(read_so_far.len()).ok() != count {
        return Err(GhError::invalid(source, "incomplete comment list"));
    }
    Ok(read_so_far)
}

/// Every run of every check of commit `head`, read by SHA.
fn checks(runner: &Runner, repo: &Repo, head: &str) -> Result<Vec<HeadCheck>, GhError> {
    let source = format!("gh api graphql (checks of {repo}@{head})");
    let source = source.as_str();
    let extra = args(&["-f", &format!("oid={head}")]);
    let data = read(runner, source, &query_args(CHECKS_QUERY, repo, &extra))?;
    let commit = data
        .pointer("/data/repository/object")
        .filter(|commit| commit.is_object())
        .ok_or_else(|| GhError::invalid(source, "the head commit was not found"))?;
    if commit["oid"].as_str() != Some(head) {
        return Err(GhError::invalid(
            source,
            "the checks read belong to another commit than the head",
        ));
    }
    match &commit["statusCheckRollup"] {
        Value::Null => Ok(Vec::new()),
        rollup => complete(source, &rollup["contexts"], "the checks of the head")?
            .iter()
            .map(|node| check(source, node))
            .collect(),
    }
}

/// Read the merge-gate inputs of pull request `number` of `repo`.
pub fn pull_request_gate(
    runner: &Runner,
    repo: &Repo,
    number: u64,
) -> Result<PullRequestGate, GhError> {
    let source = format!("gh api graphql (merge gate of {repo}#{number})");
    let source = source.as_str();
    let data = read(
        runner,
        source,
        &query_args(QUERY, repo, &number_arg(number)),
    )?;
    let pull = pull_request(source, &data)?;
    let head = head_of(source, pull)?;
    let word = |key: &str, allowed: &[&str]| {
        pull[key]
            .as_str()
            .filter(|value| allowed.contains(value))
            .map(str::to_owned)
            .ok_or_else(|| GhError::invalid(source, format!("{key} is not one GitHub defines")))
    };
    let flag = |key: &str| {
        pull[key]
            .as_bool()
            .ok_or_else(|| GhError::invalid(source, format!("{key} is not a boolean")))
    };
    let mut unresolved = 0;
    for thread in complete(source, &pull["reviewThreads"], "the review threads")? {
        match thread["isResolved"].as_bool() {
            Some(true) => {}
            Some(false) => unresolved += 1,
            None => {
                return Err(GhError::invalid(
                    source,
                    "a review thread has no resolution",
                ));
            }
        }
    }
    let state = word("state", &["OPEN", "CLOSED", "MERGED"])?;
    let (author, _) = actor(source, &pull["author"], "the pull request's author")?;
    let base = text(source, &pull["baseRefName"], "the base branch")?.to_owned();
    let base_sha = optional_sha(&pull["baseRefOid"]);
    let potential_merge_sha = pull
        .get("potentialMergeCommit")
        .and_then(|commit| commit.get("oid"))
        .and_then(optional_sha);
    let merge_commit_sha = pull
        .get("mergeCommit")
        .and_then(|commit| commit.get("oid"))
        .and_then(optional_sha);
    let integration_sha = match state.as_str() {
        "OPEN" => potential_merge_sha.or(merge_commit_sha),
        "MERGED" => merge_commit_sha.or(potential_merge_sha),
        _ => None,
    };
    let gate = PullRequestGate {
        state,
        draft: flag("isDraft")?,
        cross_repository: flag("isCrossRepository")?,
        mergeable: word("mergeable", &["MERGEABLE", "CONFLICTING", "UNKNOWN"])?,
        open_review_requests: pull["reviewRequests"]["totalCount"]
            .as_u64()
            .ok_or_else(|| GhError::invalid(source, "the review requests have no count"))?,
        unresolved_threads: unresolved,
        comments: comments(runner, repo, number)?,
        checks: checks(runner, repo, &head)?,
        required: required_checks(runner, repo, &base)?,
        author,
        base,
        base_sha,
        integration_sha,
        head,
    };
    Ok(gate)
}

/// Read the current head SHA of pull request `number` of `repo` alone.
pub fn pull_request_head(runner: &Runner, repo: &Repo, number: u64) -> Result<String, GhError> {
    let source = format!("gh api graphql (head of {repo}#{number})");
    let source = source.as_str();
    let data = read(
        runner,
        source,
        &query_args(HEAD_QUERY, repo, &number_arg(number)),
    )?;
    head_of(source, pull_request(source, &data)?)
}
