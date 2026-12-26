//! Renders a plan to the JSON result lines the Taskalisk skill reads.
//!
//! The messages are `taskalisk.plan`, `taskalisk.frontier_node`,
//! `taskalisk.batch`, `taskalisk.node`, `taskalisk.wave`, `taskalisk.edge`
//! and `taskalisk.finding` of `docs/topics/output/README.md`
//! (flyingrobots/taskalisk#58), in its line order, for the outcome of an
//! `issue-dag-planning/2` run, ranked by [`rank`] and batched by [`select`].
//!
//! A line is the message as the Python compiler hands it to the Parley
//! writer: `event`, `_schema` and the message's fields, without the writer's
//! envelope (`t`, `seq`, `run`), which the command line adds
//! (flyingrobots/taskalisk#31). Each line is one compact JSON object with
//! its keys in sorted order and a line feed, so equal plans give identical
//! bytes. Nothing here reads or writes anything.
//!
//! # What comes from where
//!
//! The run's parameters, its outcome, the ranking and the batch give every
//! field but those a [`Display`] input carries: the titles and URLs of
//! issues and pull requests, the recoverable branches, and the persons and
//! teams the CODEOWNERS files named. Without a display input those fields
//! are left out, never made up. The plan line's `artifact_hash` digests
//! the document the renderer emits (see [`lines`]).
//!
//! An `issue.untrusted` or `pull_request.untrusted` finding carries the
//! trust gate's reasons as the admission policy gave them to the core
//! ([`UntrustedIssue`], [`UntrustedPullRequest`], flyingrobots/taskalisk#46),
//! worded as 1.x words them: the login and the step that failed, never a
//! title or a line of a body (threat model C1, C3).
//!
//! The findings about what discovery read come from the core's
//! [`Discovered`], so a run whose edges form a cycle or name an unknown
//! prerequisite, which reports no graph (rule F3), still lists them
//! (decision D13, flyingrobots/taskalisk#44).
//!
//! A `frontmatter.violation` or `frontmatter.warning` carries the core's
//! fixed message for its rule, one line per rule.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use issue_dag_core::{
    Batch, DENSITY_BAND, Discovered, Distrust, Distrusted, Edge, Finding, Graph, Identity,
    IssueRef, MeterClaim, NodeStatus, NotAdmitted, Outcome, Parameters, PlanningProfile,
    PullNotAdmitted, Ranking, Repo, Severity, Skip, Terms, UntrustedIssue, UntrustedPullRequest,
    VERIFIED_REPOSITORY_ALIASES_PROFILE, edge_density, meter_needs, rank_with_profile, select,
};
use serde_json::{Map, Value, json};

use crate::sha256;

/// The version of every message this module writes. A view's line has its
/// own ([`crate::views::RENDERING_VERSION`]).
pub const SCHEMA_VERSION: &str = "1.0.0";
const QUALIFIED_PR_SCHEMA_VERSION: &str = "1.1.0";

/// The title 1.x gives an untrusted issue, whose own is never shown
/// (threat model C3).
const UNTRUSTED_TITLE: &str = "(untrusted issue)";

/// What the adapters read beside the observations the core plans from,
/// only to show it: never an input to the plan.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Display {
    /// Planning profile used for the ranks displayed in this run.
    pub profile: PlanningProfile,
    /// The alias preview's authoritative ranking, or its unranked outcome.
    pub alias_preview: Option<AliasPreview>,
    /// The title of each issue, as GitHub returns it.
    pub titles: BTreeMap<IssueRef, String>,
    /// The URL of each issue.
    pub urls: BTreeMap<IssueRef, String>,
    /// The URL of each pull request of the home repository, by number.
    pub pull_request_urls: BTreeMap<u64, String>,
    /// URLs of pull requests in additional repositories, kept by repository and number.
    pub remote_pull_request_urls: BTreeMap<Repo, BTreeMap<u64, String>>,
    /// The repository to which home PR URLs and local branches belong.
    pub home: Option<Repo>,
    /// The local branches that name each home issue; none when absent.
    pub recoverable_branches: BTreeMap<IssueRef, Vec<String>>,
    /// For each repository (`owner/name`), the persons its CODEOWNERS file
    /// named, when the policy reads CODEOWNERS.
    pub codeowners: BTreeMap<String, Vec<String>>,
    /// For each repository, the teams its CODEOWNERS file named, which are
    /// not expanded.
    pub codeowners_teams_not_expanded: BTreeMap<String, Vec<String>>,
    /// Task-writing warnings from observed bodies and, when available, titles.
    pub body_findings: Vec<Finding>,
}

/// Rendering evidence produced by the alias planning profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AliasPreview {
    /// The planner's enrolled ranking and batch, when the graph is valid.
    pub ranked: Option<Box<(Ranking, Batch)>>,
    /// The replay command flag that accepts the original input file.
    pub input_flag: &'static str,
}

/// Why a run has no result lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotRendered {
    /// The run was rejected (rule I2): a usage error, not a plan.
    Rejected,
    /// A required observation was unavailable (rule F2): an error, not a
    /// plan.
    Incomplete,
    /// The outcome reports a graph that cannot be ranked. A run never does.
    Unranked,
}

/// The result lines of a plan, as text: one JSON object per line.
///
/// # Errors
///
/// [`NotRendered`] when the run has no plan to render.
pub fn render(
    parameters: &Parameters,
    outcome: &Outcome,
    display: Option<&Display>,
) -> Result<String, NotRendered> {
    let mut text = String::new();
    for line in lines(parameters, outcome, display)? {
        text.push_str(&line.to_string());
        text.push('\n');
    }
    Ok(text)
}

/// The result lines of a plan, in the order they are written.
///
/// The plan line's `artifact_hash` is always written: the SHA-256 of the
/// result document the renderer emits, in the 1.x shape. It equals the
/// Python's when that document holds no intended difference and no gap
/// (`docs/topics/output/README.md`).
///
/// # Errors
///
/// [`NotRendered`] when the run has no plan to render.
pub fn lines(
    parameters: &Parameters,
    outcome: &Outcome,
    display: Option<&Display>,
) -> Result<Vec<Value>, NotRendered> {
    built(parameters, outcome, display).map(|(lines, _)| lines)
}

/// The result document of a plan in the 1.x shape, as the renderer emits
/// it, with `meta.artifact_hash` as 1.x adds it: what the views
/// ([`crate::views`]) render from, as the Python renders from its result.
///
/// # Errors
///
/// [`NotRendered`] when the run has no plan to render.
pub(crate) fn result_document(
    parameters: &Parameters,
    outcome: &Outcome,
    display: Option<&Display>,
) -> Result<Value, NotRendered> {
    built(parameters, outcome, display).map(|(_, document)| document)
}

/// The result lines and the result document with its `meta`.
pub(crate) fn built(
    parameters: &Parameters,
    outcome: &Outcome,
    display: Option<&Display>,
) -> Result<(Vec<Value>, Value), NotRendered> {
    let planned;
    let (findings, graph, unknown, discovered) = match outcome {
        Outcome::Rejected(_) => return Err(NotRendered::Rejected),
        Outcome::Incomplete { .. } => return Err(NotRendered::Incomplete),
        Outcome::Invalid {
            findings,
            graph,
            unknown,
            discovered,
        } => (findings, graph.as_ref(), unknown.as_slice(), discovered),
        Outcome::Planned { findings, graph } => {
            planned = graph.discovered();
            (findings, Some(graph), &[][..], &planned)
        }
    };
    let report = Report::of(findings, unknown);
    let shown = Shown { display };
    let alias_preview = display.and_then(|display| display.alias_preview.as_ref());
    let compiled = match (graph, alias_preview) {
        (
            Some(graph),
            Some(AliasPreview {
                ranked: Some(ranked),
                ..
            }),
        ) => Some(Compiled::of(
            graph,
            ranked.0.clone(),
            ranked.1.clone(),
            None,
            &shown,
        )),
        (Some(graph), None) => {
            let profile = display.map_or(PlanningProfile::V2, |display| display.profile);
            let ranking = rank_with_profile(graph, profile).ok_or(NotRendered::Unranked)?;
            let dispatch_profile = profile.dispatch_ranking_profile();
            let dispatch_ranking = if dispatch_profile == profile {
                None
            } else {
                Some(rank_with_profile(graph, dispatch_profile).ok_or(NotRendered::Unranked)?)
            };
            let batch = select(
                graph,
                dispatch_ranking.as_ref().unwrap_or(&ranking),
                &parameters.capacities,
            );
            Some(Compiled::of(
                graph,
                ranking,
                batch,
                dispatch_ranking.map(|ranking| ranking.scores),
                &shown,
            ))
        }
        _ => None,
    };
    // Decision D13: what discovery read, whether or not the graph is
    // reported.
    let discovery = Discovery::of(discovered, &shown, &parameters.home);

    let mut plan = plan_line(parameters, &report, compiled.as_ref(), display);
    let mut out = Vec::new();
    if let Some(c) = &compiled {
        out.extend(c.frontier_lines());
        out.push(c.batch_line());
        out.extend(c.node_lines());
        out.extend(c.wave_lines());
        out.extend(c.edge_lines());
    }
    out.extend(finding_lines(&report, &discovery, compiled.as_ref()));
    if let Some(graph) = graph {
        out.extend(crate::audit::dispatch_findings(&parameters.home, graph));
    }
    if let Some(display) = display {
        out.extend(
            display
                .body_findings
                .iter()
                .map(|warning| crate::task_body::line(warning, &display.titles)),
        );
    }

    let mut document = document(&plan, &report, &discovery, compiled.as_ref());
    let hash = sha256::hex(canonical(&document).as_bytes());
    document["meta"] = json!({"artifact_hash": hash});
    plan["artifact_hash"] = json!(hash);
    out.insert(0, plan);
    Ok((out, document))
}

/// The text 1.x hashes: keys sorted, compact separators, every character
/// past ASCII escaped as `\uXXXX`, and a line feed.
fn canonical(value: &Value) -> String {
    let mut out = String::new();
    // serde_json already escapes `"`, `\\` and the C0 controls as Python
    // does; every other character outside 0x20 to 0x7E is escaped here.
    for c in value.to_string().chars() {
        if (' '..='~').contains(&c) {
            out.push(c);
        } else {
            let mut units = [0_u16; 2];
            for unit in c.encode_utf16(&mut units) {
                let _ = write!(out, "\\u{unit:04x}");
            }
        }
    }
    out.push('\n');
    out
}

/// The display input, when given.
struct Shown<'a> {
    display: Option<&'a Display>,
}

impl Shown<'_> {
    /// Looks one value up.
    fn get<K: Ord, V: Clone>(
        &self,
        map: impl Fn(&Display) -> &BTreeMap<K, V>,
        key: &K,
    ) -> Option<V> {
        self.display.and_then(|d| map(d).get(key).cloned())
    }

    fn pull_url(&self, repo: &Repo, number: u64) -> Option<&str> {
        let display = self.display?;
        if display.home.as_ref().is_none_or(|home| home == repo) {
            display.pull_request_urls.get(&number).map(String::as_str)
        } else {
            display
                .remote_pull_request_urls
                .get(repo)?
                .get(&number)
                .map(String::as_str)
        }
    }

    /// Adds an issue's title to an object, when shown; an untrusted
    /// issue's is never its own.
    fn title(&self, fields: &mut Map<String, Value>, id: &IssueRef, untrusted: bool) {
        if self.display.is_none() {
            return;
        }
        let title = if untrusted {
            Some(UNTRUSTED_TITLE.to_owned())
        } else {
            self.get(|d| &d.titles, id)
        };
        if let Some(title) = title {
            fields.insert("title".into(), json!(title));
        }
    }

    /// Adds an issue's URL to an object, when a display input is given:
    /// null when it holds none, such as a replay's, whose bundle records no
    /// URL (bundle rule OB12).
    fn url(&self, fields: &mut Map<String, Value>, id: &IssueRef) {
        if self.display.is_some() {
            fields.insert("url".into(), json!(self.get(|d| &d.urls, id)));
        }
    }
}

/// One message: its fields, its event and its schema.
pub(crate) fn message(name: &str, fields: Map<String, Value>) -> Value {
    message_at(name, SCHEMA_VERSION, fields)
}

/// One message at a version of its schema: its fields, its event and its
/// schema.
pub(crate) fn message_at(name: &str, version: &str, mut fields: Map<String, Value>) -> Value {
    fields.insert("event".into(), json!(name));
    fields.insert(
        "_schema".into(),
        json!({"id": format!("taskalisk.{name}"), "version": version}),
    );
    Value::Object(fields)
}

fn node_message(name: &str, fields: Map<String, Value>) -> Value {
    let has_qualified_link = fields
        .get("linked_open_prs")
        .and_then(Value::as_array)
        .is_some_and(|pulls| pulls.iter().any(|pull| pull.get("repository").is_some()));
    let version = if has_qualified_link {
        QUALIFIED_PR_SCHEMA_VERSION
    } else {
        SCHEMA_VERSION
    };
    message_at(name, version, fields)
}

pub(crate) fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// References as text, in the order given.
fn texts<'a>(ids: impl IntoIterator<Item = &'a IssueRef>) -> Vec<String> {
    ids.into_iter().map(ToString::to_string).collect()
}

/// References as text, sorted as text (the 1.x order).
fn sorted_texts<'a>(ids: impl IntoIterator<Item = &'a IssueRef>) -> Vec<String> {
    let mut out = texts(ids);
    out.sort();
    out
}

/// The findings of a run, by what they mean for the plan line.
struct Report<'a> {
    /// G4: the nodes on or behind a cycle.
    cyclic: Vec<&'a Finding>,
    /// X3: each unknown prerequisite as (task, prerequisite), in the 1.x
    /// order: by task as text, then in the task's `.blocked_by` order.
    unknown: Vec<(&'a IssueRef, &'a IssueRef)>,
    /// Every other violation.
    violations: Vec<&'a Finding>,
    /// The warnings.
    warnings: Vec<&'a Finding>,
}

impl<'a> Report<'a> {
    fn of(findings: &'a BTreeSet<Finding>, unknown: &'a [Edge]) -> Self {
        let mut report = Self {
            cyclic: Vec::new(),
            unknown: Vec::new(),
            violations: Vec::new(),
            warnings: Vec::new(),
        };
        for f in findings {
            match (f.severity(), f.label()) {
                (Severity::Warning, _) => report.warnings.push(f),
                (Severity::Error, "G4") => report.cyclic.push(f),
                (Severity::Error, "X3") => {}
                (Severity::Error, _) => report.violations.push(f),
            }
        }
        // The core lists them by task as read, each task's as declared; a
        // stable sort by the task as text gives the 1.x order.
        report.unknown = unknown.iter().map(|e| (&e.to, &e.from)).collect();
        report
            .unknown
            .sort_by_cached_key(|(task, _)| task.to_string());
        // 1.x checks unknown prerequisites before it looks for a cycle, so
        // a run with both is `unresolved` and names no cyclic node. The
        // core still reports every G4 finding (F4, F5); this is the 1.x
        // document leaving them out, an intended difference of the
        // renderer recorded in docs/topics/output/README.md.
        if !report.unknown.is_empty() {
            report.cyclic.clear();
        }
        report
    }
}

fn plan_line(
    parameters: &Parameters,
    report: &Report,
    compiled: Option<&Compiled>,
    display: Option<&Display>,
) -> Value {
    let mut error_codes = Vec::new();
    let outcome = if compiled.is_some() {
        "compiled"
    } else if display.is_some_and(|display| display.alias_preview.is_some())
        && !report.violations.is_empty()
        && report.cyclic.is_empty()
        && report.unknown.is_empty()
    {
        "invalid"
    } else if report.cyclic.is_empty() {
        error_codes.push("graph.unresolved_prerequisites");
        "unresolved"
    } else {
        error_codes.push("graph.cycle");
        "cycle"
    };
    if !report.violations.is_empty() {
        error_codes.push("frontmatter.invalid");
    }
    let violating: BTreeSet<&IssueRef> = report.violations.iter().map(|f| &f.subject).collect();
    let mut fields = object(json!({
        "mode": "github",
        "outcome": outcome,
        "ok": compiled.is_some() && error_codes.is_empty(),
        "error_codes": error_codes,
        "source": source(parameters, display),
        "violating_issues": violating.len(),
        "relationships": {"compared": false},
    }));
    if let Some(c) = compiled {
        fields.insert("metrics".into(), c.metrics());
        fields.insert("open_frontier_count".into(), json!(c.ranking.ready.len()));
        fields.insert("frontier".into(), json!(texts(&c.ranking.ready)));
        fields.insert("batch".into(), json!(texts(&c.batch.selected)));
    }
    let profile = display.map_or(PlanningProfile::V2, |display| display.profile);
    let (version, identity) = if display.is_some_and(|display| display.alias_preview.is_some()) {
        ("1.4.0", VERIFIED_REPOSITORY_ALIASES_PROFILE)
    } else {
        let version = match profile {
            PlanningProfile::WeightedCriticalPath => "1.1.0",
            PlanningProfile::V3 => "1.2.0",
            PlanningProfile::V4 => "1.3.0",
            PlanningProfile::LifecycleAudit => "1.5.0",
            _ => return message("plan", fields),
        };
        (version, profile.id())
    };
    fields.insert("planning_profile".into(), json!(identity));
    if matches!(
        profile,
        PlanningProfile::V3 | PlanningProfile::V4 | PlanningProfile::LifecycleAudit
    ) {
        fields["source"]["schema"] = json!(profile.latest_format().as_str());
        fields["source"]["formats"] = json!(profile.latest_format().admitted());
    }
    message_at("plan", version, fields)
}

/// The plan line's `source`: the home repository, the roots as given and
/// the trust in force.
fn source(parameters: &Parameters, display: Option<&Display>) -> Value {
    let lower = |items: Vec<String>| -> Vec<String> {
        let set: BTreeSet<String> = items.into_iter().map(|s| s.to_lowercase()).collect();
        set.into_iter().collect()
    };
    let scope = &parameters.read_scope;
    let mut trust = object(json!({
        "owners": lower(scope.owners.iter().cloned().collect()),
        "repos": lower(scope.repositories.iter().map(ToString::to_string).collect()),
        "logins": lower(parameters.trust.logins.iter().map(|l| login(l)).collect()),
    }));
    match (parameters.trust.codeowners, display) {
        (false, _) => {
            trust.insert("codeowners".into(), Value::Null);
            trust.insert("codeowners_teams_not_expanded".into(), json!({}));
        }
        (true, Some(d)) => {
            trust.insert("codeowners".into(), json!(d.codeowners));
            trust.insert(
                "codeowners_teams_not_expanded".into(),
                json!(d.codeowners_teams_not_expanded),
            );
        }
        (true, None) => {}
    }
    json!({
        "kind": "issue-frontmatter",
        "schema": "issue-dag/2",
        "repository": parameters.home.to_string(),
        "roots": parameters.roots,
        "trust": trust,
    })
}

/// An allowlist entry as the identity it names (rule AD3): a bot's as
/// `bot:<name>`, which is how 1.x writes it, a person's as the name.
fn login(entry: &str) -> String {
    let identity = Identity::of_entry(entry);
    if identity.bot {
        format!("bot:{}", identity.name)
    } else {
        identity.name
    }
}

pub(crate) fn lock_args(holds: &BTreeSet<String>, meters: &[MeterClaim]) -> Option<Vec<String>> {
    let mut args = Vec::new();
    for (name, slots) in meter_needs(meters) {
        let slots = u32::try_from(slots).ok()?;
        let name = lock_meter_name(&name);
        args.push("--sem".to_owned());
        args.push(if slots == 1 {
            name
        } else {
            format!("{name}*{slots}")
        });
    }
    let mut hold_args = BTreeSet::new();
    for hold in holds {
        let path = hold.strip_suffix('/').unwrap_or(hold);
        // Reject keys that would change identity in the lock store.
        if path.split('/').any(|part| matches!(part, "" | "." | ".."))
            || path.bytes().any(|byte| byte.is_ascii_control())
        {
            return None;
        }
        let prefix = if path.starts_with('-') { "./" } else { "" };
        hold_args.insert(format!("{prefix}{path}/"));
    }
    args.extend(hold_args);
    Some(args)
}

fn lock_meter_name(name: &str) -> String {
    const ENCODED_PREFIX: &str = "taskalisk-hex-";
    let plain = name
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'));
    if plain && !name.starts_with(ENCODED_PREFIX) {
        return name.to_owned();
    }
    let mut encoded = ENCODED_PREFIX.to_owned();
    for byte in name.bytes() {
        let _ = write!(encoded, "{byte:02x}");
    }
    encoded
}

/// A reported graph with its ranking, its batch and what the lines derive
/// from them.
struct Compiled<'a> {
    graph: &'a Graph,
    ranking: Ranking,
    batch: Batch,
    /// Published priority scores when the frontier uses the weighted score.
    dispatch_scores: Option<BTreeMap<IssueRef, u64>>,
    /// The open nodes, sorted as text.
    open: Vec<&'a IssueRef>,
    /// The children in the reduced graph (G5), sorted as text.
    children: BTreeMap<&'a IssueRef, Vec<&'a IssueRef>>,
    /// The parents in the reduced graph, sorted as text.
    parents: BTreeMap<&'a IssueRef, Vec<&'a IssueRef>>,
    /// The wave of each open node (K7).
    wave: BTreeMap<&'a IssueRef, usize>,
    /// The completed prerequisites of each open node.
    completed: BTreeMap<&'a IssueRef, Vec<&'a IssueRef>>,
    /// The redundant edges with the node each is implied through.
    redundant: Vec<Value>,
    /// The 1.x node object of each open node.
    docs: BTreeMap<&'a IssueRef, Map<String, Value>>,
}

impl<'a> Compiled<'a> {
    fn of(
        graph: &'a Graph,
        ranking: Ranking,
        batch: Batch,
        dispatch_scores: Option<BTreeMap<IssueRef, u64>>,
        shown: &Shown,
    ) -> Self {
        let mut open: Vec<&IssueRef> = graph
            .nodes
            .iter()
            .filter(|(_, n)| !n.complete)
            .map(|(id, _)| id)
            .collect();
        open.sort_by_cached_key(ToString::to_string);
        let mut raw_children: BTreeMap<&IssueRef, Vec<&IssueRef>> = BTreeMap::new();
        let mut children: BTreeMap<&IssueRef, Vec<&IssueRef>> = BTreeMap::new();
        let mut parents: BTreeMap<&IssueRef, Vec<&IssueRef>> = BTreeMap::new();
        for edge in &graph.edges {
            raw_children.entry(&edge.from).or_default().push(&edge.to);
            if !graph.redundant.contains(edge) {
                children.entry(&edge.from).or_default().push(&edge.to);
                parents.entry(&edge.to).or_default().push(&edge.from);
            }
        }
        for list in raw_children
            .values_mut()
            .chain(children.values_mut())
            .chain(parents.values_mut())
        {
            list.sort_by_cached_key(ToString::to_string);
        }
        let mut wave = BTreeMap::new();
        for (k, ids) in ranking.waves.iter().enumerate() {
            for id in ids {
                if let Some((key, _)) = graph.nodes.get_key_value(id) {
                    wave.insert(key, k);
                }
            }
        }
        let mut completed: BTreeMap<&IssueRef, Vec<&IssueRef>> = BTreeMap::new();
        for e in &graph.satisfied {
            completed.entry(&e.to).or_default().push(&e.from);
        }
        let redundant = redundant(graph, &open, &raw_children, &wave);
        let mut compiled = Self {
            graph,
            ranking,
            batch,
            dispatch_scores,
            open,
            children,
            parents,
            wave,
            completed,
            redundant,
            docs: BTreeMap::new(),
        };
        compiled.docs = compiled
            .open
            .iter()
            .map(|&id| (id, compiled.node_doc(id, shown)))
            .collect();
        compiled
    }

    fn children_of(&self, id: &IssueRef) -> &[&'a IssueRef] {
        self.children.get(id).map_or(&[], Vec::as_slice)
    }

    fn parents_of(&self, id: &IssueRef) -> &[&'a IssueRef] {
        self.parents.get(id).map_or(&[], Vec::as_slice)
    }

    fn status(&self, id: &IssueRef) -> NodeStatus {
        self.graph
            .nodes
            .get(id)
            .and_then(|n| n.status)
            .unwrap_or(NodeStatus::Open)
    }

    fn terms(&self, id: &IssueRef) -> Terms {
        self.ranking.terms.get(id).copied().unwrap_or_default()
    }

    fn score(&self, id: &IssueRef) -> u64 {
        self.ranking.scores.get(id).copied().unwrap_or(0)
    }

    fn metrics(&self) -> Value {
        let n = self.open.len();
        let raw = self.graph.edges.len();
        let reduced = raw - self.graph.redundant.len();
        let density = edge_density(self.graph).unwrap_or(0.0);
        let isolated: Vec<String> = self
            .open
            .iter()
            .filter(|id| self.children_of(id).is_empty() && self.parents_of(id).is_empty())
            .map(ToString::to_string)
            .collect();
        let mut metrics = json!({
            "merged_count": self.graph.nodes.values().filter(|n| n.complete).count(),
            "open_node_count": n,
            "raw_open_edge_count": raw,
            "reduced_open_edge_count": reduced,
            "transitive_redundant_edges_removed_count": self.graph.redundant.len(),
            "edge_density": density,
            "edge_density_band_ok": n <= 1 || (DENSITY_BAND.0..=DENSITY_BAND.1).contains(&density),
            "max_parallel_width": self.ranking.waves.iter().map(Vec::len).max().unwrap_or(0),
            "critical_path_length": self.ranking.critical_path.len(),
            "critical_path": texts(&self.ranking.critical_path),
            "isolated_open_node_count": isolated.len(),
            "isolated_open_nodes": isolated,
        });
        if let Some(weighted) = &self.ranking.weighted_critical_path {
            metrics["weighted_critical_path"] = json!(texts(&weighted.nodes));
            metrics["weighted_critical_path_hours"] = json!(weighted.total_hours);
            metrics["default_size_hours"] = json!(weighted.default_hours);
        }
        metrics
    }

    /// A node as 1.x writes it in its result document; its lines add their
    /// own fields.
    fn node_doc(&self, id: &IssueRef, shown: &Shown) -> Map<String, Value> {
        let node = &self.graph.nodes[id];
        let completed = self.completed.get(id).into_iter().flatten().copied();
        let wave = self.wave.get(id).copied().unwrap_or(0);
        let terms = self.terms(id);
        let (kind, workstream) = match node.task_type {
            Some(t) => (t.as_str(), t.as_str()),
            None if node.opaque => ("opaque", "unassigned"),
            None => ("task", "unassigned"),
        };
        let pulls: Vec<Value> = node
            .pull_requests
            .iter()
            .map(|p| {
                let mut pull = object(json!({"number": p.number, "isDraft": p.draft}));
                if p.repository != Repo::of(id) {
                    pull.insert("repository".into(), json!(p.repository.to_string()));
                }
                if let Some(url) = shown.pull_url(&p.repository, p.number) {
                    pull.insert("url".into(), json!(url));
                }
                Value::Object(pull)
            })
            .collect();
        let mut fields = object(json!({
            "id": id.to_string(),
            "type": kind,
            "workstream": workstream,
            "milestone": null,
            "in_filter": true,
            "status": self.status(id).as_str(),
            "derived_status": if wave == 0 { "open-frontier" } else { "blocked" },
            "linked_open_prs": pulls,
            "completed_parents": sorted_texts(completed),
            "open_parents": texts(self.parents_of(id).iter().copied()),
            "directly_unlocks": texts(self.children_of(id).iter().copied()),
            "transitive_unblocks_count": terms.descendants,
            "critical_path_remaining_depth": terms.critical_path_depth,
            "priority_score": self.score(id),
            "holds": node.holds,
            "meters": meters(id, self.graph),
            "opaque": node.opaque,
            "untrusted": node.untrusted,
            "size_hours": node.size_hours,
        }));
        if let Some(display) = shown.display {
            shown.title(&mut fields, id, node.untrusted);
            shown.url(&mut fields, id);
            let branches = display
                .recoverable_branches
                .get(id)
                .cloned()
                .unwrap_or_default();
            fields.insert("recoverable_branches".into(), json!(branches));
        }
        fields
    }

    fn frontier_lines(&self) -> Vec<Value> {
        self.ranking
            .ready
            .iter()
            .enumerate()
            .map(|(i, id)| {
                let mut fields = self.docs.get(id).cloned().unwrap_or_default();
                let terms: Map<String, Value> = self
                    .terms(id)
                    .points()
                    .iter()
                    .map(|&(name, value, weight, points)| {
                        (
                            name.to_owned(),
                            json!({"value": value, "weight": weight, "points": points}),
                        )
                    })
                    .collect();
                fields.insert("rank".into(), json!(i + 1));
                fields.insert("wave".into(), json!(0));
                fields.insert(
                    "score".into(),
                    json!({"total": self.terms(id).total(), "terms": terms}),
                );
                node_message("frontier_node", fields)
            })
            .collect()
    }

    /// Selected members, with lock arguments on the versioned batch line only.
    fn members(&self, include_lock_args: bool) -> Vec<Value> {
        self.batch
            .selected
            .iter()
            .map(|id| {
                let doc = self.docs.get(id).cloned().unwrap_or_default();
                let mut member: Map<String, Value> = doc
                    .into_iter()
                    .filter(|(k, _)| {
                        matches!(
                            k.as_str(),
                            "id" | "title"
                                | "url"
                                | "workstream"
                                | "priority_score"
                                | "holds"
                                | "meters"
                        )
                    })
                    .collect();
                if let Some(score) = self
                    .dispatch_scores
                    .as_ref()
                    .and_then(|scores| scores.get(id))
                {
                    member.insert("priority_score".into(), json!(score));
                }
                if include_lock_args
                    && let Some(node) = self.graph.nodes.get(id)
                    && (!node.holds.is_empty() || !node.meters.is_empty())
                {
                    member.insert(
                        "lock_args".into(),
                        json!(lock_args(&node.holds, &node.meters)),
                    );
                }
                Value::Object(member)
            })
            .collect()
    }

    fn skipped(&self) -> Vec<Value> {
        self.batch
            .skipped
            .iter()
            .map(|(id, skip)| {
                let reason = match skip {
                    Skip::HoldsConflict => skip.reason().to_owned(),
                    Skip::SemaphoreFull(names) => format!(
                        "{}: {}",
                        skip.reason(),
                        names.iter().cloned().collect::<Vec<_>>().join(", ")
                    ),
                };
                json!({"id": id.to_string(), "reason": reason})
            })
            .collect()
    }

    fn batch_line(&self) -> Value {
        let members = self.members(true);
        let version = if members
            .iter()
            .any(|member| member.get("lock_args").is_some())
        {
            "1.1.0"
        } else {
            SCHEMA_VERSION
        };
        message_at(
            "batch",
            version,
            object(json!({
                "members": members,
                "skipped": self.skipped(),
                "semaphores_with_unknown_capacity_treated_as_1": self.batch.unknown_capacity,
            })),
        )
    }

    fn node_lines(&self) -> Vec<Value> {
        let mut out = Vec::new();
        for (k, ids) in self.ranking.waves.iter().enumerate().skip(1) {
            for id in ids {
                let mut fields = self.docs.get(id).cloned().unwrap_or_default();
                fields.insert("wave".into(), json!(k));
                out.push(node_message("node", fields));
            }
        }
        out
    }

    fn wave_lines(&self) -> Vec<Value> {
        self.ranking
            .waves
            .iter()
            .enumerate()
            .map(|(k, ids)| {
                message(
                    "wave",
                    object(json!({"wave": k, "label": format!("Wave {k}"), "ids": texts(ids)})),
                )
            })
            .collect()
    }

    /// The reduced edges, as 1.x writes them: by source, then target, as
    /// text.
    fn edges(&self) -> Vec<Value> {
        let mut out = Vec::new();
        for &u in &self.open {
            for &v in self.children_of(u) {
                out.push(json!({
                    "from": u.to_string(),
                    "to": v.to_string(),
                    "evidence": format!("frontmatter: {v} .blocked_by {u}"),
                }));
            }
        }
        out
    }

    fn edge_lines(&self) -> Vec<Value> {
        self.edges()
            .into_iter()
            .map(|e| message("edge", object(e)))
            .collect()
    }

    /// The redundant edges (G5), each with the node it is implied through.
    fn redundant(&self) -> Vec<Value> {
        self.redundant.clone()
    }

    /// The result document of a compiled plan, in the 1.x shape, as the
    /// renderer emits it.
    fn document(&self, plan: &Value, source: &Value, frontmatter: &Value) -> Value {
        let ranked = |ids: &[IssueRef]| -> Vec<Value> {
            ids.iter()
                .filter_map(|id| self.docs.get(id).cloned().map(Value::Object))
                .collect()
        };
        let waves: Map<String, Value> = self
            .ranking
            .waves
            .iter()
            .enumerate()
            .map(|(k, ids)| (format!("Wave {k}"), json!(ranked(ids))))
            .collect();
        json!({
            "ok": plan["ok"],
            "metrics": plan["metrics"],
            "edges": self.edges(),
            "transitive_redundant_edges_removed": self.redundant(),
            "soft_or_low_confidence_edges": [],
            "unknown_dependencies": [],
            "stale_merged_hints": [],
            "open_frontier_count": self.ranking.ready.len(),
            "open_frontier_ranked": ranked(&self.ranking.ready),
            "conflict_free_frontier_batch": self.members(false),
            "batch_skipped": self.skipped(),
            "semaphores_with_unknown_capacity_treated_as_1": self.batch.unknown_capacity,
            "waves": waves,
            "source": source,
            "frontmatter": frontmatter,
        })
    }
}

/// The 1.x result's `source`: the plan line's, and what discovery read
/// (none when the run reports no graph).
fn document_source(plan: &Value, discovery: &Discovery) -> Value {
    let mut source = object(plan["source"].clone());
    let list = |pick: fn(&Discovery) -> &Vec<Value>| json!(pick(discovery));
    source.insert("containers_excluded".into(), list(|d| &d.containers));
    source.insert("unmodeled_open_issues".into(), list(|d| &d.unmodeled));
    source.insert("untrusted_issues".into(), list(|d| &d.untrusted));
    source.insert(
        "untrusted_linked_prs".into(),
        list(|d| &d.untrusted_pull_requests),
    );
    source.insert("opaque_nodes".into(), list(|d| &d.opaque));
    source.insert("not_planned_parents".into(), list(|d| &d.not_planned));
    Value::Object(source)
}

/// The 1.x result's `frontmatter`: each issue's violation and warning
/// messages, as the core writes them.
fn document_frontmatter(report: &Report) -> Value {
    let by_subject = |list: &[&Finding]| -> BTreeMap<String, Vec<&'static str>> {
        let mut out: BTreeMap<String, Vec<&'static str>> = BTreeMap::new();
        for f in list {
            out.entry(f.subject.to_string())
                .or_default()
                .push(f.message);
        }
        out
    };
    let violations = by_subject(&report.violations);
    json!({
        "violating_issues": violations.len(),
        "violations": violations,
        "warnings": by_subject(&report.warnings),
    })
}

/// The result document `artifact_hash` digests: the 1.x document's shape,
/// with what the renderer emits. It is the Python's document exactly when
/// it holds no intended difference and no gap (docs/topics/output).
fn document(
    plan: &Value,
    report: &Report,
    discovery: &Discovery,
    compiled: Option<&Compiled>,
) -> Value {
    let source = document_source(plan, discovery);
    let frontmatter = document_frontmatter(report);
    if let Some(c) = compiled {
        let mut doc = c.document(plan, &source, &frontmatter);
        if !report.violations.is_empty() {
            doc["error"] = json!(format!(
                "{} issue(s) have invalid frontmatter",
                doc["frontmatter"]["violating_issues"]
            ));
        }
        return doc;
    }
    if plan["outcome"] == "invalid" {
        return json!({
            "ok": false,
            "error": "Invalid frontmatter",
            "source": source,
            "frontmatter": frontmatter,
        });
    }
    if report.cyclic.is_empty() {
        let unknown: Vec<Value> = report
            .unknown
            .iter()
            .map(|(task, p)| json!({"node": task.to_string(), "unknown_prerequisite": p.to_string()}))
            .collect();
        json!({
            "ok": false,
            "error": "Unresolved prerequisites: unknown references and/or stale (merged) hints",
            "unknown_dependencies": unknown,
            "stale_merged_hints": [],
            "soft_or_low_confidence_edges": [],
            "source": source,
            "frontmatter": frontmatter,
        })
    } else {
        json!({
            "ok": false,
            "error": "Cycle detected in hard structural edges",
            "cyclic_nodes": sorted_texts(report.cyclic.iter().map(|f| &f.subject)),
            "unknown_dependencies": [],
            "stale_merged_hints": [],
            "source": source,
            "frontmatter": frontmatter,
        })
    }
}

/// The redundant edges (G5) by source, then target, as text, each with
/// the first child of its source, as text, that reaches its target.
///
/// Reachability is a bit set of descendants per node, built from the last
/// wave back (every child is in a later wave than its parent), and each
/// edge is looked up in the redundant set by key, so a dense graph costs
/// O(N·E/64) to index and O(R·deg) to name.
fn redundant<'a>(
    graph: &'a Graph,
    open: &[&'a IssueRef],
    raw_children: &BTreeMap<&'a IssueRef, Vec<&'a IssueRef>>,
    wave: &BTreeMap<&'a IssueRef, usize>,
) -> Vec<Value> {
    if graph.redundant.is_empty() {
        return Vec::new();
    }
    let index: BTreeMap<&IssueRef, usize> =
        open.iter().enumerate().map(|(i, &id)| (id, i)).collect();
    let words = open.len().div_ceil(64);
    let mut below = vec![vec![0_u64; words]; open.len()];
    let mut by_wave: Vec<&IssueRef> = open.to_vec();
    by_wave.sort_by_key(|id| std::cmp::Reverse(wave.get(id).copied().unwrap_or(0)));
    for u in by_wave {
        let Some(&ui) = index.get(u) else { continue };
        let mut set = vec![0_u64; words];
        for c in raw_children.get(u).into_iter().flatten() {
            if let Some(&ci) = index.get(c) {
                set[ci / 64] |= 1 << (ci % 64);
                for (word, child) in set.iter_mut().zip(&below[ci]) {
                    *word |= child;
                }
            }
        }
        below[ui] = set;
    }
    let reaches = |w: &IssueRef, v: usize| {
        index
            .get(w)
            .is_some_and(|&wi| below[wi][v / 64] >> (v % 64) & 1 == 1)
    };
    let mut out = Vec::new();
    for &u in open {
        let raw = raw_children.get(u).map_or(&[][..], Vec::as_slice);
        for &v in raw {
            let edge = Edge {
                from: u.clone(),
                to: v.clone(),
            };
            let Some(&vi) = index.get(v) else { continue };
            if !graph.redundant.contains(&edge) {
                continue;
            }
            if let Some(w) = raw.iter().find(|&&w| w != v && reaches(w, vi)) {
                out.push(json!({"from": u.to_string(), "to": v.to_string(), "implied_via": w.to_string()}));
            }
        }
    }
    out
}

/// A node's meter claims as written.
fn meters(id: &IssueRef, graph: &Graph) -> Value {
    let claims = graph.nodes.get(id).map_or(&[][..], |n| n.meters.as_slice());
    json!(
        claims
            .iter()
            .map(|m| json!({"name": m.name, "slots": m.slots}))
            .collect::<Vec<_>>()
    )
}

/// What discovery read that is not a node (rule W1), as 1.x lists it in
/// its result's `source`.
struct Discovery {
    containers: Vec<Value>,
    unmodeled: Vec<Value>,
    untrusted: Vec<Value>,
    untrusted_pull_requests: Vec<Value>,
    opaque: Vec<Value>,
    not_planned: Vec<Value>,
}

impl Discovery {
    /// Each list in the order 1.x writes it: the order discovery read the
    /// issues in (`Graph::visit_order`); not-planned prerequisites by task
    /// read, then in its `.blocked_by` order (`Graph::not_planned_order`);
    /// untrusted pull requests in the order they were observed.
    fn of<'a>(found: &'a Discovered, shown: &Shown, home: &Repo) -> Self {
        let position: BTreeMap<&IssueRef, usize> = found
            .visit_order
            .iter()
            .enumerate()
            .map(|(i, id)| (id, i))
            .collect();
        let read = |id: &IssueRef| position.get(id).copied().unwrap_or(usize::MAX);
        let in_order = |mut ids: Vec<&'a IssueRef>| -> Vec<&'a IssueRef> {
            ids.sort_by_key(|id| read(id));
            ids
        };
        let containers = in_order(found.containers.keys().collect())
            .into_iter()
            .map(|id| {
                let mut c = object(json!({"id": id.to_string(), "number": id.number()}));
                shown.title(&mut c, id, false);
                Value::Object(c)
            })
            .collect();
        let unmodeled = in_order(found.unmodeled.iter().collect())
            .into_iter()
            .map(|id| {
                let mut u = object(json!({"id": id.to_string()}));
                shown.title(&mut u, id, false);
                shown.url(&mut u, id);
                Value::Object(u)
            })
            .collect();
        let untrusted = in_order(found.untrusted_issue_reasons.keys().collect())
            .into_iter()
            .map(|id| {
                let named_by = found.opaque.get(id).map_or(&[][..], |n| &n.named_by[..]);
                untrusted_issue(id, &found.untrusted_issue_reasons[id], named_by, shown)
            })
            .collect();
        let untrusted_pull_requests = found
            .untrusted_pull_request_reasons
            .iter()
            .map(|p| untrusted_pull_request(p, shown, home))
            .collect();
        let opaque_ids = found
            .opaque
            .iter()
            .filter(|(_, n)| n.opaque && !n.untrusted)
            .map(|(id, _)| id)
            .collect();
        let opaque = in_order(opaque_ids)
            .into_iter()
            .map(|id| {
                let node = &found.opaque[id];
                // Every document that names it, containers included, in the
                // order discovery read them, as 1.x lists them.
                let referenced_by = texts(&node.named_by);
                let mut o = object(json!({
                    "id": id.to_string(),
                    "state": if node.complete { "closed" } else { "open" },
                    "referenced_by": referenced_by,
                }));
                shown.title(&mut o, id, false);
                Value::Object(o)
            })
            .collect();
        let not_planned = found
            .not_planned_order
            .iter()
            .map(|e| {
                let mut n =
                    object(json!({"parent": e.from.to_string(), "child": e.to.to_string()}));
                let untrusted = found.untrusted_issue_reasons.contains_key(&e.from);
                shown.title(&mut n, &e.from, untrusted);
                Value::Object(n)
            })
            .collect();
        Self {
            containers,
            unmodeled,
            untrusted,
            untrusted_pull_requests,
            opaque,
            not_planned,
        }
    }
}

/// Why an actor is not trusted in `repo`, worded as 1.x words it.
fn distrust_text(why: &Distrust, repo: &Repo) -> String {
    match why {
        Distrust::Deleted => "no login (deleted user)".to_owned(),
        Distrust::OutOfScope => format!("{repo} is outside the trusted repositories"),
        Distrust::Bot => "bot actors are trusted only by --trust <login>[bot]".to_owned(),
        Distrust::Association(association) => format!("association {association}"),
        Distrust::Permission(Some(permission)) => {
            let shown = if permission.is_empty() {
                "none"
            } else {
                permission
            };
            format!("permission {shown} on {repo} is below write")
        }
        Distrust::Permission(None) => format!("not a collaborator of {repo}"),
    }
}

/// One actor's reason, `<role> <login>: <why>`, as 1.x words it.
fn actor_reason(role: &str, d: &Distrusted, repo: &Repo) -> String {
    let login = d.login.as_deref().unwrap_or("(none)");
    format!("{role} {login}: {}", distrust_text(&d.why, repo))
}

/// An untrusted issue as 1.x lists it: never its title (threat model C3).
fn untrusted_issue(
    id: &IssueRef,
    issue: &UntrustedIssue,
    named_by: &[IssueRef],
    shown: &Shown,
) -> Value {
    let repo = Repo::of(id);
    let reasons: Vec<String> = match &issue.reason {
        NotAdmitted::Author(d) => vec![actor_reason("author", d, &repo)],
        NotAdmitted::Editors(editors) => editors
            .iter()
            .map(|d| actor_reason("editor", d, &repo))
            .collect(),
    };
    let mut u = object(json!({
        "id": id.to_string(),
        "state": if issue.closed { "closed" } else { "open" },
        "author": issue.author,
        "reasons": reasons,
        "referenced_by": texts(named_by),
    }));
    shown.url(&mut u, id);
    Value::Object(u)
}

/// An untrusted pull request as 1.x lists it.
fn untrusted_pull_request(pull: &UntrustedPullRequest, shown: &Shown, home: &Repo) -> Value {
    let reason = match &pull.reason {
        PullNotAdmitted::NotSameRepository => "head is not a branch of this repository".to_owned(),
        PullNotAdmitted::Author(d) => distrust_text(&d.why, &pull.repository),
    };
    let mut p = object(json!({
        "number": pull.number,
        "author": pull.author,
        "cross_repository": pull.cross_repository,
        "closes": texts(&pull.closes),
        "reason": reason,
    }));
    if pull.repository != *home {
        p.insert("repository".into(), json!(pull.repository.to_string()));
    }
    if let Some(url) = shown.pull_url(&pull.repository, pull.number) {
        p.insert("url".into(), json!(url));
    }
    Value::Object(p)
}

fn finding(
    code: &str,
    subject: Option<String>,
    text: Option<String>,
    detail: Option<Value>,
) -> Value {
    let mut fields = Map::new();
    fields.insert("code".into(), json!(code));
    if let Some(subject) = subject {
        fields.insert("subject".into(), json!(subject));
    }
    if let Some(text) = text {
        fields.insert("message".into(), json!(text));
    }
    if let Some(detail) = detail {
        fields.insert("detail".into(), detail);
    }
    let version = if code == "pull_request.untrusted"
        && fields
            .get("detail")
            .and_then(|detail| detail.get("repository"))
            .is_some()
    {
        QUALIFIED_PR_SCHEMA_VERSION
    } else {
        SCHEMA_VERSION
    };
    message_at("finding", version, fields)
}

fn field(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_owned()
}

/// Every finding, in the 1.x order of codes.
fn finding_lines(
    report: &Report,
    discovery: &Discovery,
    compiled: Option<&Compiled>,
) -> Vec<Value> {
    let mut out = discovery_findings(discovery);
    for (code, list) in [
        ("frontmatter.violation", &report.violations),
        ("frontmatter.warning", &report.warnings),
    ] {
        for f in list {
            let text = if f.code().as_str() == "profile.D3" {
                crate::published_scope::out_of_scope_finding(f.message, f.concerns.as_ref(), true)
            } else {
                f.message.to_owned()
            };
            out.push(finding(code, Some(f.subject.to_string()), Some(text), None));
        }
    }
    if let Some(c) = compiled {
        for e in c.redundant() {
            let (u, v, w) = (field(&e, "from"), field(&e, "to"), field(&e, "implied_via"));
            out.push(finding(
                "edge.redundant",
                Some(format!("{u}->{v}")),
                Some(format!("{u} -> {v} is implied via {w}")),
                Some(e),
            ));
        }
    }
    for (task, prerequisite) in &report.unknown {
        out.push(finding(
            "prerequisite.unknown",
            Some(task.to_string()),
            Some(format!(
                "{task} names {prerequisite}, which is neither open nor completed"
            )),
            Some(
                json!({"node": task.to_string(), "unknown_prerequisite": prerequisite.to_string()}),
            ),
        ));
    }
    for id in sorted_texts(report.cyclic.iter().map(|f| &f.subject)) {
        out.push(finding(
            "graph.cyclic_node",
            Some(id.clone()),
            Some(format!("{id} is on or behind a cycle of hard edges")),
            None,
        ));
    }
    out
}

/// The findings about what discovery read (rule W1).
fn discovery_findings(d: &Discovery) -> Vec<Value> {
    let mut out = Vec::new();
    for c in &d.containers {
        let id = field(c, "id");
        out.push(finding(
            "container.excluded",
            Some(id.clone()),
            Some(format!(
                "{id} is a container: its children are nodes and it is not"
            )),
            Some(c.clone()),
        ));
    }
    for u in &d.unmodeled {
        let id = field(u, "id");
        out.push(finding(
            "issue.unmodeled",
            Some(id.clone()),
            Some(format!(
                "{id} is an open home issue without frontmatter; it is not a node"
            )),
            Some(u.clone()),
        ));
    }
    for u in &d.untrusted {
        let id = field(u, "id");
        let reasons: Vec<&str> = u["reasons"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        out.push(finding(
            "issue.untrusted",
            Some(id.clone()),
            Some(format!(
                "{id} failed the trust gate: {}",
                reasons.join("; ")
            )),
            Some(u.clone()),
        ));
    }
    for p in &d.untrusted_pull_requests {
        let pull_id = p["repository"].as_str().map_or_else(
            || p["number"].to_string(),
            |repo| format!("{repo}#{}", p["number"]),
        );
        let closes: Vec<&str> = p["closes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        out.push(finding(
            "pull_request.untrusted",
            None,
            Some(format!(
                "pull request {} closing {} has no effect: {}",
                pull_id,
                closes.join(", "),
                field(p, "reason")
            )),
            Some(p.clone()),
        ));
    }
    for o in &d.opaque {
        let id = field(o, "id");
        let by: Vec<&str> = o["referenced_by"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let blocks = if by.is_empty() {
            "nothing".to_owned()
        } else {
            by.join(", ")
        };
        out.push(finding(
            "issue.opaque",
            Some(id.clone()),
            Some(format!(
                "{id} has no frontmatter; it blocks {blocks} until it closes"
            )),
            Some(o.clone()),
        ));
    }
    for n in &d.not_planned {
        let (parent, child) = (field(n, "parent"), field(n, "child"));
        out.push(finding(
            "parent.not_planned",
            Some(parent.clone()),
            Some(format!(
                "{parent} closed as not planned and still satisfies the edge to {child}; review it"
            )),
            Some(n.clone()),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::canonical;

    /// Each expected text is what Python writes for the same value:
    /// `json.dumps(v, sort_keys=True, separators=(",", ":")) + "\n"`.
    #[test]
    fn canonical_text_is_what_python_writes() {
        let controls: String = (0_u8..0x20).map(char::from).collect();
        let cases = [
            (
                json!({"k": controls}),
                r#"{"k":"\u0000\u0001\u0002\u0003\u0004\u0005\u0006\u0007\b\t\n\u000b\f\r\u000e\u000f\u0010\u0011\u0012\u0013\u0014\u0015\u0016\u0017\u0018\u0019\u001a\u001b\u001c\u001d\u001e\u001f"}"#,
            ),
            (json!({"k": "\u{7f}"}), r#"{"k":"\u007f"}"#),
            (json!({"k": "\u{e9}"}), r#"{"k":"\u00e9"}"#),
            (json!({"k": "\u{1f600}"}), r#"{"k":"\ud83d\ude00"}"#),
            (json!({"k": "\u{2028}"}), r#"{"k":"\u2028"}"#),
            (json!({"k": "\" \\ / ~"}), r#"{"k":"\" \\ / ~"}"#),
            (
                json!({"b": [1, 0.1786, 0.0, null, true], "a\u{7f}": {"\u{e9}": "x"}}),
                r#"{"a\u007f":{"\u00e9":"x"},"b":[1,0.1786,0.0,null,true]}"#,
            ),
        ];
        for (value, python) in cases {
            assert_eq!(canonical(&value), format!("{python}\n"), "{value}");
        }
    }
}
