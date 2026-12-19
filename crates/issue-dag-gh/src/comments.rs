//! REST issue comments: read one comment by its immutable ID, and replace
//! that comment's body (taskalisk/taskalisk#279). The publisher never
//! creates or deletes a comment, and never writes an issue body through
//! this module.

use issue_dag_core::Repo;
use serde_json::Value;

use crate::GhForge;
use crate::error::GhError;
use crate::run::Refusal;
use crate::write::{WriteFailure, response};

/// One issue comment, as GitHub's REST API returns it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueComment {
    /// The comment's immutable ID.
    pub id: u64,
    /// The entire comment body.
    pub body: String,
    /// The author's login, empty when GitHub omitted the user.
    pub author: String,
    /// The parent issue's number.
    pub issue: u64,
    /// The repository named by `issue_url`, `OWNER/REPO`.
    pub repository: String,
}

impl GhForge {
    /// `GET repos/<owner>/<repo>/issues/comments/<id>`. `Ok(None)` is HTTP
    /// 404: the comment is missing.
    ///
    /// # Errors
    ///
    /// A [`GhError`] when the read fails other than with 404, or when the
    /// response cannot be read as a comment.
    pub fn issue_comment(&self, repo: &Repo, id: u64) -> Result<Option<IssueComment>, GhError> {
        let path = format!("repos/{repo}/issues/comments/{id}");
        let source = format!("gh api {path}");
        match self.runner.run(&source, &["api".to_owned(), path]) {
            Ok(bytes) => parse_comment(&source, &bytes).map(Some),
            Err(Refusal::NotFound) => Ok(None),
            Err(Refusal::Failed(error)) => Err(error),
        }
    }

    /// One `PATCH repos/<owner>/<repo>/issues/comments/<id>` with
    /// `{"body": ...}` on standard input. Made once: a failure is returned,
    /// never retried.
    ///
    /// # Errors
    ///
    /// A [`WriteFailure`] when `gh` fails. The request may have been
    /// applied before the failure.
    pub fn replace_comment(&self, repo: &Repo, id: u64, body: &str) -> Result<(), WriteFailure> {
        let path = format!("repos/{repo}/issues/comments/{id}");
        let source = format!("gh api -X PATCH {path}");
        let argv: Vec<String> = ["api", "-X", "PATCH", &path, "--input", "-"]
            .iter()
            .map(|a| (*a).to_owned())
            .collect();
        let input = serde_json::json!({ "body": body }).to_string();
        response(
            self.runner.run_with(&source, &argv, Some(input.as_bytes())),
            &source,
        )
        .map(|_| ())
    }
}

fn parse_comment(source: &str, bytes: &[u8]) -> Result<IssueComment, GhError> {
    let invalid = |why: &str| GhError::invalid(source, why.to_owned());
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|error| invalid(&format!("unparseable JSON: {error}")))?;
    let id = value["id"]
        .as_u64()
        .ok_or_else(|| invalid("the comment has no id"))?;
    let body = value["body"]
        .as_str()
        .ok_or_else(|| invalid("the comment has no body"))?
        .to_owned();
    let author = value["user"]["login"].as_str().unwrap_or("").to_owned();
    let issue_url = value["issue_url"]
        .as_str()
        .ok_or_else(|| invalid("the comment has no issue_url"))?;
    let (repository, issue) = parse_issue_url(issue_url)
        .ok_or_else(|| invalid("the comment's issue_url is not a repository issue"))?;
    Ok(IssueComment {
        id,
        body,
        author,
        issue,
        repository,
    })
}

fn parse_issue_url(url: &str) -> Option<(String, u64)> {
    let rest = url
        .strip_prefix("https://api.github.com/repos/")
        .or_else(|| url.strip_prefix("https://github.com/"))?;
    let (repo, issue) = rest.split_once("/issues/")?;
    let issue = issue.split(['/', '#', '?']).next()?;
    let issue = issue.parse().ok()?;
    if repo.split('/').count() != 2 {
        return None;
    }
    Some((repo.to_owned(), issue))
}
