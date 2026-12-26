//! Isolated eligibility for one captured task. No settings, forge, leases or runner.

use std::collections::BTreeSet;
use std::path::Path;

use issue_dag_core::{Bundle, IssueRef, Observed, Outcome, PlanningProfile};
use serde_json::{Value, json};

use super::{Failure, approval, batch_exclusion, check_unmodeled, nonbatch_exclusion};
use crate::parley::Run;
use crate::{render, replay, task_body};

const PLAN: Failure = Failure::new("preflight.plan", "a successful captured plan is required");
const TASK: Failure = Failure::new(
    "preflight.task",
    "the capture must contain a trusted open task",
);

pub struct Request {
    pub bundle: String,
    pub issue: IssueRef,
    pub digest: String,
}

impl Request {
    pub fn parse(words: &[String]) -> Option<Self> {
        let [command, dry, offline, source, bundle, flag, value] = words else {
            return None;
        };
        if command != "execute"
            || dry != "--dry-run"
            || offline != "--offline"
            || source != "--from-bundle"
            || bundle.is_empty()
            || bundle.starts_with('-')
            || flag != "--approved-body"
        {
            return None;
        }
        let (reference, digest) = approval(value)?;
        Some(Self {
            bundle: bundle.clone(),
            issue: IssueRef::parse(reference)?,
            digest: digest.into(),
        })
    }

    pub fn evaluate(&self, run: &mut Run<'_>, path: &Path) {
        let Some(text) = replay::read(run, "--from-bundle", "bundle", path) else {
            return;
        };
        let Some((bundle, outcome, profile)) = replay::planned(run, "--from-bundle", &text) else {
            return;
        };
        match self.check(&bundle, &outcome, profile) {
            Ok(detail) => record(run, &detail),
            Err(failure) => run.error(
                failure.code,
                &failure.message,
                failure.remedy,
                Some(false),
                failure.context,
            ),
        }
    }

    fn check(
        &self,
        bundle: &Bundle,
        outcome: &Outcome,
        profile: PlanningProfile,
    ) -> Result<Value, Failure> {
        let Outcome::Planned { graph, .. } = outcome else {
            return Err(PLAN);
        };
        let parameters = &bundle.parameters;
        let observations = &bundle.observations;
        let display = replay::recorded_display(parameters, observations, outcome, profile, None);
        let lines = render::lines(parameters, outcome, Some(&display)).map_err(|_| PLAN)?;
        let plan = lines.first().ok_or(PLAN)?;
        if plan["ok"] != true || plan["violating_issues"] != 0 {
            return Err(PLAN);
        }
        let artifact = plan["artifact_hash"].as_str().ok_or(PLAN)?;
        check_unmodeled(graph, &parameters.home, &BTreeSet::new(), artifact)?;
        let node = graph
            .nodes
            .get(&self.issue)
            .filter(|node| !node.complete && !node.opaque && !node.untrusted)
            .ok_or(TASK)?;
        let Some(Observed::Value(body)) = observations.bodies.get(&self.issue) else {
            return Err(TASK);
        };
        let hash = task_body::approval_digest(&body.text);
        let issue = self.issue.to_string();
        let batch = plan["batch"].as_array().ok_or(PLAN)?;
        // The bundle captures the plan, never the host lease inventory.
        let reason = if batch.iter().any(|member| member == &issue) {
            batch_exclusion(node, false, &hash, Some(&self.digest), true)
        } else {
            Some(nonbatch_exclusion(
                node,
                false,
                graph.ready.contains(&self.issue),
            ))
        };
        Ok(json!({
            "issue": issue,
            "eligible": reason.is_none(),
            "reason": reason,
            "body_sha256": hash,
            "approved_sha256": self.digest,
            "artifact_hash": artifact,
            "planning_profile": profile.id(),
            "authorizes_launch": false,
        }))
    }
}

fn record(run: &mut Run<'_>, decision: &Value) {
    if !run.redact(&mut decision.clone()).is_empty() {
        run.error(
            "preflight.redacted",
            "redaction would alter the captured decision",
            None,
            Some(false),
            None,
        );
        return;
    }
    let refused = decision["eligible"] != true;
    run.step(
        "check isolated execution eligibility",
        "compare the captured batch and task body with the requested approval",
        Some(json!({"preflight": decision})),
    );
    if refused {
        run.error(
            "preflight.ineligible",
            "captured task is ineligible",
            Some("Inspect the preflight reason in the receipt and review the task again."),
            Some(false),
            None,
        );
    }
}
