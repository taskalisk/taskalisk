//! This module owns the GitHub open-issue inventory used by a failed-plan backlog.

use std::process::Command;

use serde_json::{Value, json};

const QUERY: &str = "query($owner: String!, $name: String!, $endCursor: String) {
  repository(owner: $owner, name: $name) {
    nameWithOwner
    issues(states: OPEN, first: 100, after: $endCursor, orderBy: {field: CREATED_AT, direction: ASC}) {
      totalCount
      pageInfo { hasNextPage endCursor }
      nodes { number title state updatedAt milestone { title } }
    }
  }
}";

/// Page every open issue of `repository` through `gh`.
///
/// # Errors
///
/// `gh` fails, or the pages are incomplete or change during the read.
pub fn fetch(repository: &str) -> Result<Value, String> {
    let (owner, name) = repository
        .split_once('/')
        .ok_or_else(|| "failed plan has no home repository".to_owned())?;
    let output = Command::new("gh")
        .args([
            "api",
            "graphql",
            "--paginate",
            "--slurp",
            "-f",
            &format!("query={QUERY}"),
            "-f",
            &format!("owner={owner}"),
            "-f",
            &format!("name={name}"),
        ])
        .output()
        .map_err(|_| "Could not read all open issues. Check gh access and retry.".to_owned())?;
    if !output.status.success() {
        return Err("Could not read all open issues. Check gh access and retry.".to_owned());
    }
    let pages: Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| "Missing GitHub issue inventory.".to_owned())?;
    inventory(repository, &pages)
}

/// Assemble one inventory object from paginated GraphQL pages.
///
/// # Errors
///
/// The pages are missing, incomplete, or change during the read.
pub fn inventory(repository: &str, pages: &Value) -> Result<Value, String> {
    let pages = pages
        .as_array()
        .filter(|pages| !pages.is_empty())
        .ok_or_else(|| "Missing GitHub issue inventory.".to_owned())?;
    let total = pages[0]["data"]["repository"]["issues"]["totalCount"]
        .as_u64()
        .ok_or_else(|| "Missing GitHub issue inventory.".to_owned())?;
    let mut issues = Vec::new();
    for (index, page) in pages.iter().enumerate() {
        let repo = &page["data"]["repository"];
        let connection = &repo["issues"];
        let next = index + 1 < pages.len();
        if page["errors"]
            .as_array()
            .is_some_and(|errors| !errors.is_empty())
            || repo["nameWithOwner"]
                .as_str()
                .is_none_or(|name| !name.eq_ignore_ascii_case(repository))
            || connection["totalCount"] != total
            || !connection["nodes"].is_array()
            || connection["pageInfo"]["hasNextPage"] != next
        {
            return Err(
                "Incomplete or changing GitHub issue inventory. Retry the plan.".to_owned(),
            );
        }
        issues.extend(
            connection["nodes"]
                .as_array()
                .into_iter()
                .flatten()
                .cloned(),
        );
    }
    if issues.len() as u64 != total {
        return Err("GitHub issue count changed during pagination. Retry the plan.".to_owned());
    }
    Ok(json!({
        "repository": repository,
        "totalCount": total,
        "issues": issues,
    }))
}
