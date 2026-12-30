//! The read-only lifecycle audit.

mod closures;
mod inventory;
mod local;

use std::collections::BTreeSet;
use std::path::Path;

use issue_dag_core::{Admission, Parameters, Repo};
use issue_dag_gh::{GhForge, LifecyclePull};
use serde_json::{Value, json};

use crate::cli::{self, Arguments, Failure};
use crate::parley::{Run, schema_ref, schemas};

pub const COMMAND: &str = "audit";
const FINDING: (&str, &str) = ("taskalisk.lifecycle_finding", "1.0.0");
pub const CAPABILITY_FINDING: (&str, &str) = ("taskalisk.capability_finding", "1.0.0");
pub const CAPABILITY_AUDIT: (&str, &str) = ("taskalisk.capability_audit", "1.0.0");
const OUTPUT: [((&str, &str), &str); 5] = [
    (
        FINDING,
        include_str!("../../../skills/taskalisk/schemas/taskalisk.lifecycle_finding.schema.json"),
    ),
    (
        CAPABILITY_FINDING,
        include_str!("../../../skills/taskalisk/schemas/taskalisk.capability_finding.schema.json"),
    ),
    (
        CAPABILITY_AUDIT,
        include_str!("../../../skills/taskalisk/schemas/taskalisk.capability_audit.schema.json"),
    ),
    (
        schemas::ERROR,
        include_str!("../schemas/parley.error.schema.json"),
    ),
    (
        schemas::STARTUP_FAILED,
        include_str!("../schemas/parley.startup.failed.schema.json"),
    ),
];

pub fn effects() -> Value {
    json!({"reads":["GitHub issue and pull-request history","Git branches, worktrees and ancestry"],"writes":[],"network":true,"idempotent":true})
}

pub fn describe(run: &mut Run<'_>, include_schemas: bool) {
    let mut eff = effects();
    eff["bookkeeping"] = run.bookkeeping();
    let emits: Vec<_> = OUTPUT
        .iter()
        .map(|((id, version), _)| json!({"id":id,"version":version}))
        .collect();
    run.describe(json!({"event":"command","name":COMMAND,"intent":"Report task lifecycle findings from observed pull requests, issues and local Git state.","effects":eff,"secrets":cli::SECRETS,"emits":emits}), schemas::COMMAND);
    if include_schemas {
        for ((id, version), raw) in OUTPUT {
            let schema = serde_json::from_str::<Value>(raw).expect("embedded audit schema");
            run.describe(
                json!({"event":"schema","id":id,"version":version,"schema":schema}),
                schemas::SCHEMA,
            );
        }
    }
}

fn finding(
    home: &Repo,
    rule: &str,
    subject: &str,
    classification: &str,
    evidence: &Value,
) -> Value {
    json!({"event":"lifecycle_finding", "_schema":schema_ref(FINDING), "repository":home.to_string(),
        "rule":rule,"subject":subject,"classification":classification,"withhold_dispatch":rule=="L2","evidence":evidence})
}

fn missing_link(home: &Repo, row: &LifecyclePull) -> Value {
    finding(
        home,
        if row.merged_at.is_some() { "L1h" } else { "L1" },
        &format!("{home}#{}", row.pull.number),
        "violation",
        &json!({"source":"closingIssuesReferences","closing_references":row.pull.closes.iter().map(ToString::to_string).collect::<Vec<_>>(),"head":row.head_oid,"merged_at":row.merged_at}),
    )
}

fn read_history(forge: &GhForge, p: &Parameters) -> Result<Vec<LifecyclePull>, String> {
    let mut admission = Admission::new(forge, &p.read_scope, &p.trust.logins, p.trust.codeowners);
    let mut pulls = Vec::new();
    let mut cursor = None;
    let mut cursors = BTreeSet::new();
    let mut numbers = BTreeSet::new();
    loop {
        let page = forge
            .lifecycle_pull_page(cursor.as_deref())
            .map_err(|e| e.to_string())?;
        for row in page.pulls {
            if !numbers.insert(row.pull.number) {
                return Err("PR listed twice across history pages".into());
            }
            if admission
                .pull_request_admitted(&row.pull, &p.home)
                .map_err(|e| format!("PR admission unavailable: {e:?}"))?
            {
                pulls.push(row);
            }
        }
        let Some(next) = page.next else {
            return Ok(pulls);
        };
        if !cursors.insert(next.clone()) || cursors.len() >= 200 {
            return Err("repeated cursor or history page bound reached".into());
        }
        cursor = Some(next);
    }
}

pub fn live(run: &mut Run<'_>, arguments: &Arguments, cwd: &Path) -> u8 {
    let resolved = match cli::live_home(cwd, arguments.repo.as_deref()) {
        Ok(resolved) => resolved,
        Err(error) => {
            Failure::gh(&error).report(run);
            return 2;
        }
    };
    cli::report_live_home(run, &resolved);
    let Some(p) = cli::live_parameters(run, arguments, resolved.home.clone(), &resolved.dir) else {
        return 2;
    };
    let forge = GhForge::new(resolved.home.clone()).current_dir(&resolved.dir);
    let (findings, invalid) = match audit(&forge, &p, &resolved.dir) {
        Ok(rows) => rows,
        Err(e) => {
            run.error(
                "audit.observation_unavailable",
                &e,
                Some("verify the recorded inventory and retry"),
                Some(true),
                None,
            );
            return 2;
        }
    };
    let failed = findings.iter().any(|f| f["classification"] != "removable");
    for row in findings {
        run.result(row);
    }
    if invalid.is_empty() {
        u8::from(failed)
    } else {
        run.error(
            "frontmatter.invalid",
            "some audited issues have invalid frontmatter",
            Some("inspect the listed issue documents"),
            Some(false),
            Some(json!({"issues":invalid.iter().map(ToString::to_string).collect::<Vec<_>>()})),
        );
        2
    }
}

fn audit(
    forge: &GhForge,
    p: &Parameters,
    repo_dir: &Path,
) -> Result<(Vec<Value>, Vec<issue_dag_core::IssueRef>), String> {
    let rows = read_history(forge, p)?;
    let inventory = inventory::read(forge, p, &rows)?;
    let mut findings: Vec<_> = rows
        .iter()
        .filter(|row| {
            !row.pull
                .closes
                .iter()
                .any(|id| inventory.tasks.contains_key(id))
        })
        .map(|row| missing_link(&p.home, row))
        .collect();
    findings.extend(closures::findings(p, forge, &inventory)?);
    let git = issue_dag_git::GitRepository::open(repo_dir).map_err(|e| e.to_string())?;
    findings.extend(local::findings(&p.home, &inventory, &rows, &git)?);
    Ok((findings, inventory.invalid))
}

/// Report the same L2 hold from live and captured branch comparisons.
pub fn dispatch_findings(home: &Repo, graph: &issue_dag_core::Graph) -> Vec<Value> {
    graph.lifecycle_holds.iter().flat_map(|(id,holds)|holds.iter().map(move |hold|{
        let b=&hold.branch;
        finding(home,"L2",&id.to_string(),if hold.inventory_unavailable.is_some() {"unavailable"} else {"violation"},
            &json!({"object":"branch","branch":b.name,"base":hold.base,"head":b.head,"ahead":b.ahead,"behind":b.behind,"inventory_unavailable":hold.inventory_unavailable}))
    })).collect()
}

/// Read and retain local branch tips relative to the forge's observed base.
pub fn planning_work(
    forge: &GhForge,
    repo_dir: &Path,
) -> issue_dag_core::Observed<issue_dag_core::lifecycle_audit::LocalWork> {
    use issue_dag_core::lifecycle_audit::{LocalWork, WorkBranch};
    use issue_dag_core::{BranchScope, Observed};
    let collect = || -> Result<LocalWork, String> {
        let (default_branch, base) = forge.lifecycle_base().map_err(|e| e.to_string())?;
        let git = issue_dag_git::GitRepository::open(repo_dir).map_err(|e| e.to_string())?;
        let mut branches = Vec::new();
        for b in git
            .read_branches()
            .map_err(|e| e.to_string())?
            .into_iter()
            .filter(|b| b.scope == BranchScope::Local && b.name != default_branch)
        {
            let counts = git
                .read_ahead_behind(&b.head, &base)
                .map_err(|e| e.to_string())?;
            branches.push(WorkBranch {
                name: b.name,
                head: b.head,
                ahead: counts.ahead,
                behind: counts.behind,
            });
        }
        Ok(LocalWork {
            default_branch,
            base,
            branches,
        })
    };
    match collect() {
        Ok(v) => Observed::Value(v),
        Err(e) => Observed::Unavailable(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use issue_dag_core::{IssueRef, Observed, PullRequest};

    fn pull(home: &Repo, number: u64, closes: Vec<IssueRef>, merged: bool) -> LifecyclePull {
        LifecyclePull {
            pull: PullRequest {
                number,
                repository: home.clone(),
                head_repository: Some(home.clone()),
                cross_repository: Some(false),
                author: None,
                draft: Observed::Value(false),
                closes,
            },
            head_ref: "task/1-work".into(),
            head_oid: "abc".into(),
            merged_at: merged.then(|| "2026-01-01T00:00:00Z".into()),
        }
    }

    #[test]
    fn a_merged_pull_without_a_task_link_is_l1h_and_an_open_one_is_l1() {
        let home = Repo::parse("o/r").unwrap();
        let merged = missing_link(&home, &pull(&home, 9, Vec::new(), true));
        assert_eq!(merged["rule"], "L1h");
        assert_eq!(merged["classification"], "violation");
        assert_eq!(merged["evidence"]["closing_references"], json!([]));
        let open = missing_link(&home, &pull(&home, 8, Vec::new(), false));
        assert_eq!(open["rule"], "L1");
        assert!(open["evidence"]["merged_at"].is_null());
    }

    #[test]
    fn a_closing_reference_to_an_inventoried_task_suppresses_the_missing_link() {
        let home = Repo::parse("o/r").unwrap();
        let id = IssueRef::parse("o/r#1").unwrap();
        let linked = pull(&home, 9, vec![id.clone()], true);
        assert!(
            linked.pull.closes.iter().any(|linked| linked == &id),
            "trusted association present"
        );
        let empty = pull(&home, 10, Vec::new(), true);
        let rows = [linked, empty];
        let emitted: Vec<_> = rows
            .iter()
            .filter(|row| !row.pull.closes.iter().any(|linked| linked == &id))
            .map(|row| missing_link(&home, row))
            .collect();
        assert_eq!(emitted.len(), 1);
        assert_eq!(emitted[0]["rule"], "L1h");
        assert_eq!(emitted[0]["subject"], "o/r#10");
    }
}
