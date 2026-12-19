//! Read one admitted task for review, without selecting work or granting approval.

use std::path::Path;

use issue_dag_core::{
    Admission, Forge, IssueRef, IssueState, Judgement, Kind, Observed, Parameters, Repo,
    admit_through,
};
use issue_dag_gh::{GhForge, repository_of};
use serde_json::{Value, json};

use super::{Failure, Options, PROFILE, SETTINGS};
use crate::runner::load_operator_settings;
use crate::{cli, human, parley, render, task_body};

pub(super) const RESULT: (&str, &str) = ("taskalisk.body_preview", "1.0.0");
pub(super) const SCHEMA: &str =
    include_str!("../../../../skills/taskalisk/schemas/taskalisk.body_preview.schema.json");
const INCOMPLETE: Failure = Failure::new(
    "preflight.preview_incomplete",
    "could not verify the complete issue body and edit history",
);
const REFUSED: Failure = Failure::new(
    "preflight.preview_refused",
    "preview requires an open, trusted task at the requested address in the checkout's scope",
);

pub(super) fn effects() -> Value {
    json!({"reads": ["GitHub", "local checkout", "operator settings"],
        "writes": [], "network": true, "idempotent": true})
}

pub(super) fn read(
    run: &mut crate::parley::Run<'_>,
    cwd: &Path,
    options: &Options,
    reference: &IssueRef,
    secrets: &[String],
) -> Result<Value, Failure> {
    let checkout = cwd.join(options.repo.as_deref().unwrap_or_else(|| Path::new(".")));
    let repository = cli::open_worktree(&checkout).map_err(|_| INCOMPLETE)?;
    let dir = repository.path();
    let mut arguments = cli::Arguments::default();
    if let Some(config) = &options.config {
        arguments.trust = load_operator_settings(&cwd.join(config), dir)
            .map_err(|_| SETTINGS)?
            .trust;
    }
    arguments.trust.extend(options.trust.iter().cloned());
    let home = repository_of("gh", &[], dir).map_err(|_| INCOMPLETE)?;
    let published = match crate::published_scope::load(&home, dir) {
        Ok(published) => published,
        Err(error) => {
            if crate::published_scope::working_tree_copy(dir) {
                run.step(
                    "ignored the working-tree .taskalisk/scope.toml",
                    "a checkout copy is never read-scope authority; the published default-branch file is",
                    None,
                );
            }
            return Err(Failure::published(error));
        }
    };
    let mut parameters = cli::parameters(&arguments, home.clone());
    parameters
        .read_scope
        .owners
        .extend(published.owners.iter().cloned());
    parameters
        .read_scope
        .repositories
        .extend(published.repositories.iter().cloned());
    cli::record_published_scope(run, &arguments, &parameters, &published);
    let forge = GhForge::new(home).current_dir(dir);
    let text = task(&forge, &parameters, reference)?;
    let (body, digest) = task_body::approval_preview(&text);
    let mut fields = json!({
        "issue": reference.to_string(), "body": body, "body_sha256": digest,
        "approved_body": format!("{reference}={digest}"),
    });
    // A redacted preview could pair unseen bytes with a copyable approval.
    let mut redactions = Vec::new();
    parley::scrub(&mut fields, secrets, "", &mut redactions);
    if !redactions.is_empty() {
        return Err(Failure::new(
            "preflight.preview_redacted",
            "the complete preview would expose a declared secret",
        ));
    }
    Ok(render::message("body_preview", render::object(fields)))
}

fn task(forge: &GhForge, parameters: &Parameters, reference: &IssueRef) -> Result<String, Failure> {
    let repo = Repo::of(reference);
    if !parameters.read_scope.contains(&repo) {
        return Err(REFUSED);
    }
    let requested = std::slice::from_ref(reference);
    forge.prepare_issues(requested);
    let Observed::Value(issue) = forge.issue(reference).map_err(|_| INCOMPLETE)? else {
        return Err(INCOMPLETE);
    };
    let mut admission = Admission::new(
        forge,
        &parameters.read_scope,
        &parameters.trust.logins,
        parameters.trust.codeowners,
    );
    let author = issue.author.as_ref();
    if issue.address != *reference
        || issue.pull_request
        || issue.state != IssueState::Open
        || !admission
            .trusted(author, &repo, issue.author_association.as_deref())
            .map_err(|_| INCOMPLETE)?
    {
        return Err(REFUSED);
    }
    // Preflight's batched reader checks the address and body on every history page.
    forge.prepare_bodies(requested);
    let Observed::Value(body) = forge.body(reference).map_err(|_| INCOMPLETE)? else {
        return Err(INCOMPLETE);
    };
    if !admission
        .editors_trusted(author, &body, &repo)
        .map_err(|_| INCOMPLETE)?
    {
        return Err(REFUSED);
    }
    match admit_through(&body.text, Some(reference), PROFILE.latest_format()) {
        Judgement::Valid { record, .. } if record.kind == Kind::Task => Ok(body.text),
        _ => Err(REFUSED),
    }
}

pub(super) fn prose(line: &Value) -> Option<String> {
    if line["event"] != "body_preview" {
        return human::render(line);
    }
    // JSON quoting distinguishes literal escapes, trailing whitespace and a final LF.
    let body = line["body"]
        .as_str()?
        .split_inclusive('\n')
        .map(|part| human::hs(&Value::String(json!(part).to_string())))
        .collect::<Vec<_>>()
        .join("\n");
    Some(format!(
        "Review {} (one JSON string per line)\n{body}\n\nTo approve after review, pass\n--approved-body {}",
        human::hs(&line["issue"]),
        human::hs(&line["approved_body"])
    ))
}
