//! Line-accurate Markdown clause, condition, runtime profile, and requirement
//! extraction for backlog capability auditing (`taskalisk/taskalisk#667`).

use std::collections::BTreeSet;

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Parser, Tag, TagEnd};

use crate::create_inventory::{FrontmatterState, InventoryIssue};
use crate::create_suggestions::{
    ActionPolarity, ClauseTokens, DeliveryTarget, IssueEvidenceProfile, KnownIssueIds,
    SectionField, VerbStage, analyze_clause_tokens, extract_issue_evidence,
};
use crate::observation::Repo;
use crate::reference::IssueRef;

use super::{EvidenceLocation, RuntimeProfile};

/// Maximum clauses indexed per issue for line-accurate capability spans.
const MAX_AUDITED_CLAUSES: usize = 64;

/// How a required capability was established on a consumer issue.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RequirementOrigin {
    /// Declared `.blocked_by` reference in issue frontmatter.
    DeclaredBlockedBy,
    /// Item or sentence inside `## Prerequisites`.
    PrerequisitesSection,
    /// Explicit dependency/ordering phrase (`"requires ..."`, `"depends on ..."`, `"is required before ..."`).
    ExplicitDependencyClause,
    /// Integration or verification verb stage consuming a named capability object.
    StageConsumption,
}

impl RequirementOrigin {
    /// Stable wire identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DeclaredBlockedBy => "declared_blocked_by",
            Self::PrerequisitesSection => "prerequisites_section",
            Self::ExplicitDependencyClause => "explicit_dependency_clause",
            Self::StageConsumption => "stage_consumption",
        }
    }
}

/// One line-accurate prose clause extracted from an issue title or Markdown body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditedClause {
    /// Section owning this clause.
    pub field: SectionField,
    /// 1-based line number in the normalized body (`1` for `Title`).
    pub line: usize,
    /// Whether this clause came from a Markdown list item.
    pub is_list_item: bool,
    /// Cleaned single-line excerpt.
    pub excerpt: String,
    /// Lexical token and stage analysis.
    pub tokens: ClauseTokens,
    /// Inline-code and versioned contract identifiers.
    pub identifiers: BTreeSet<String>,
    /// Runtime profiles mentioned in this clause.
    pub runtime_profiles: BTreeSet<RuntimeProfile>,
    /// Delivery targets mentioned in this clause.
    pub delivery_targets: BTreeSet<DeliveryTarget>,
    /// Explicit version or commit pin mentioned in this clause, when present.
    pub version_pin: Option<String>,
    /// Whether this clause explicitly states a capability is unavailable, unimplemented, or stubbed.
    pub explicit_unavailable: bool,
    /// Whether this clause explicitly states another task or concern proceeds independently.
    pub explicit_independent: bool,
}

/// Normalized required prerequisite capability extracted from a consumer issue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequiredCapabilitySpec {
    /// Structural origin of the requirement.
    pub origin: RequirementOrigin,
    /// Concise human-readable capability summary.
    pub summary: String,
    /// Constructive capability noun-core stems.
    pub core_tokens: BTreeSet<String>,
    /// Exact inline-code or contract identifiers required.
    pub identifiers: BTreeSet<String>,
    /// Optional explicit package, module, or repository scope hint.
    pub scope_hint: Option<String>,
    /// Required runtime profiles (empty = target-neutral).
    pub runtime_profiles: BTreeSet<RuntimeProfile>,
    /// Required delivery environment targets (empty = delivery-neutral).
    pub delivery_targets: BTreeSet<DeliveryTarget>,
    /// Required version or revision pin when explicitly specified.
    pub version_pin: Option<String>,
    /// Explicit `owner/repo#N` issue cited by this requirement, when present.
    pub referenced_issue: Option<IssueRef>,
    /// Exact source location on the consumer issue.
    pub location: EvidenceLocation,
}

/// Normalized supplied capability extracted from a provider issue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SuppliedCapabilitySpec {
    /// Concise summary of the supplied capability.
    pub summary: String,
    /// Constructive capability noun-core stems.
    pub core_tokens: BTreeSet<String>,
    /// Exact inline-code or contract identifiers supplied.
    pub identifiers: BTreeSet<String>,
    /// Runtime profiles covered by this supply clause.
    pub runtime_profiles: BTreeSet<RuntimeProfile>,
    /// Delivery targets covered by this supply clause.
    pub delivery_targets: BTreeSet<DeliveryTarget>,
    /// Supplied version or revision pin when specified.
    pub version_pin: Option<String>,
    /// Source location on the provider issue.
    pub location: EvidenceLocation,
}

/// Indexed capability evidence profile for one backlog [`InventoryIssue`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditedIssueProfile {
    /// Underlying inventory issue.
    pub issue: InventoryIssue,
    /// `#664` directional evidence profile for pairwise reuse.
    pub evidence: IssueEvidenceProfile,
    /// Canonical and verified same-number historical `stale_id` identities.
    pub known_ids: KnownIssueIds,
    /// Whether this issue is open, non-container, and has zero open declared `.blocked_by` blockers.
    pub in_apparent_frontier: bool,
    /// Active open pull requests linked to this issue.
    pub active_prs: Vec<IssueRef>,
    /// Issue-wide runtime profile qualifiers (`Title`, `Outcome`, `Scope`, `Acceptance`).
    pub runtime_profiles: BTreeSet<RuntimeProfile>,
    /// Issue-wide delivery target qualifiers (`Title`, `Outcome`, `Scope`, `Acceptance`).
    pub delivery_targets: BTreeSet<DeliveryTarget>,
    /// Issue-wide explicit version pin when declared.
    pub version_pin: Option<String>,
    /// All line-numbered clauses.
    pub clauses: Vec<AuditedClause>,
    /// Extracted prerequisite requirements (populated for open/active consumer tasks).
    pub requirements: Vec<RequiredCapabilitySpec>,
    /// Extracted supplied capabilities.
    pub supplies: Vec<SuppliedCapabilitySpec>,
    /// Whether explicit text in this issue marks its promised capability unavailable/deferred.
    pub provider_unavailable: bool,
    /// Witness span when `provider_unavailable` is true.
    pub unavailable_location: Option<EvidenceLocation>,
}

/// Extract an [`AuditedIssueProfile`] with 1-based line numbers and condition facets.
#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "indexes line-accurate Markdown clauses, runtime/delivery/version qualifiers, availability caveats, supplies, and consumer requirements in one deterministic pass"
)]
pub fn extract_audited_issue_profile(
    issue: &InventoryIssue,
    in_apparent_frontier: bool,
    active_prs: Vec<IssueRef>,
) -> AuditedIssueProfile {
    let evidence = extract_issue_evidence(&issue.title, &issue.body);
    let known_ids = KnownIssueIds {
        canonical: Some(issue.id.clone()),
        authored: (issue.graph.frontmatter == FrontmatterState::StaleId
            && issue
                .graph
                .authored_id
                .as_ref()
                .is_some_and(|authored| u64::from(authored.number()) == issue.number))
        .then(|| issue.graph.authored_id.clone())
        .flatten(),
    };

    let source_id = format!("issue:{}", issue.id);
    let mut clauses = Vec::new();
    let clean_title = collapse_whitespace(&issue.title);
    if !clean_title.is_empty() {
        clauses.push(build_audited_clause(
            SectionField::Title,
            1,
            false,
            &clean_title,
        ));
    }
    clauses.extend(parse_numbered_markdown_clauses(&issue.body));

    let mut runtime_profiles = BTreeSet::new();
    let mut delivery_targets = BTreeSet::new();
    let mut issue_version_pin = None;
    let mut provider_unavailable = false;
    let mut unavailable_location = None;
    let mut supplies = Vec::new();

    let has_outcome = clauses.iter().any(|c| c.field == SectionField::Outcome);

    for clause in &clauses {
        if clause.field == SectionField::OutOfScope {
            continue;
        }
        if matches!(
            clause.field,
            SectionField::Title
                | SectionField::Outcome
                | SectionField::Scope
                | SectionField::Acceptance
        ) {
            runtime_profiles.extend(clause.runtime_profiles.iter().copied());
            delivery_targets.extend(clause.delivery_targets.iter().copied());
            if issue_version_pin.is_none() {
                issue_version_pin.clone_from(&clause.version_pin);
            }
        }
        if clause.explicit_unavailable && unavailable_location.is_none() {
            provider_unavailable = true;
            unavailable_location = Some(EvidenceLocation {
                source: source_id.clone(),
                section: clause.field.as_str().to_owned(),
                line: Some(clause.line),
                excerpt: clause.excerpt.clone(),
            });
        }
        if (matches!(
            clause.field,
            SectionField::Title
                | SectionField::Outcome
                | SectionField::Scope
                | SectionField::ContractsTouched
        ) || (!has_outcome && clause.field == SectionField::Body))
            && clause.tokens.polarity == ActionPolarity::Constructive
        {
            let core = capability_core(&clause.tokens.constructive);
            if !core.is_empty() || !clause.identifiers.is_empty() {
                supplies.push(SuppliedCapabilitySpec {
                    summary: clause.excerpt.clone(),
                    core_tokens: core,
                    identifiers: clause.identifiers.clone(),
                    runtime_profiles: if clause.runtime_profiles.is_empty() {
                        runtime_profiles.clone()
                    } else {
                        clause.runtime_profiles.clone()
                    },
                    delivery_targets: if clause.delivery_targets.is_empty() {
                        delivery_targets.clone()
                    } else {
                        clause.delivery_targets.clone()
                    },
                    version_pin: clause
                        .version_pin
                        .clone()
                        .or_else(|| issue_version_pin.clone()),
                    location: EvidenceLocation {
                        source: source_id.clone(),
                        section: clause.field.as_str().to_owned(),
                        line: Some(clause.line),
                        excerpt: clause.excerpt.clone(),
                    },
                });
            }
        }
    }

    let requirements = extract_requirements(
        issue,
        &source_id,
        &clauses,
        &runtime_profiles,
        &delivery_targets,
        issue_version_pin.as_deref(),
    );

    AuditedIssueProfile {
        issue: issue.clone(),
        evidence,
        known_ids,
        in_apparent_frontier,
        active_prs,
        runtime_profiles,
        delivery_targets,
        version_pin: issue_version_pin,
        clauses,
        requirements,
        supplies,
        provider_unavailable,
        unavailable_location,
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "extracts declared .blocked_by, Prerequisites items, explicit dependency phrases, and stage-consumption clauses in strict precedence order"
)]
fn extract_requirements(
    issue: &InventoryIssue,
    source_id: &str,
    clauses: &[AuditedClause],
    default_runtimes: &BTreeSet<RuntimeProfile>,
    default_targets: &BTreeSet<DeliveryTarget>,
    default_version: Option<&str>,
) -> Vec<RequiredCapabilitySpec> {
    let mut out = Vec::new();
    let mut seen_refs = BTreeSet::new();
    let mut seen_cores: Vec<BTreeSet<String>> = Vec::new();
    let blocked_by_line = find_frontmatter_key_line(&issue.body, ".blocked_by");

    for declared in &issue.graph.blocked_by {
        seen_refs.insert(declared.clone());
        out.push(RequiredCapabilitySpec {
            origin: RequirementOrigin::DeclaredBlockedBy,
            summary: format!("Declared prerequisite {declared}"),
            core_tokens: BTreeSet::new(),
            identifiers: BTreeSet::new(),
            scope_hint: Some(Repo::of(declared).to_string()),
            runtime_profiles: default_runtimes.clone(),
            delivery_targets: default_targets.clone(),
            version_pin: default_version.map(str::to_owned),
            referenced_issue: Some(declared.clone()),
            location: EvidenceLocation {
                source: source_id.to_owned(),
                section: SectionField::FrontmatterBlockedBy.as_str().to_owned(),
                line: blocked_by_line,
                excerpt: format!(".blocked_by: {declared}"),
            },
        });
    }

    for clause in clauses {
        if clause.field == SectionField::OutOfScope || clause.explicit_independent {
            continue;
        }
        if is_no_prerequisite_placeholder(&clause.excerpt) {
            continue;
        }

        if clause.field == SectionField::Prerequisites {
            if is_editorial_directive_without_capability(&clause.excerpt) {
                continue;
            }
            let referenced = first_issue_ref(&clause.excerpt);
            if let Some(ref_id) = &referenced
                && seen_refs.contains(ref_id)
                && capability_core(&clause.tokens.constructive).is_empty()
            {
                continue;
            }
            if let Some(ref_id) = &referenced {
                seen_refs.insert(ref_id.clone());
            }
            let core = capability_core(&clause.tokens.constructive);
            if core.is_empty() && referenced.is_none() && clause.identifiers.is_empty() {
                continue;
            }
            if !core.is_empty() {
                seen_cores.push(core.clone());
            }
            out.push(build_req_from_clause(
                RequirementOrigin::PrerequisitesSection,
                source_id,
                clause,
                &clause.excerpt,
                core,
                referenced,
                default_runtimes,
                default_targets,
                default_version,
            ));
            continue;
        }

        if matches!(
            clause.field,
            SectionField::Outcome
                | SectionField::Scope
                | SectionField::Acceptance
                | SectionField::ContractsTouched
                | SectionField::Approach
                | SectionField::Body
        ) && let Some((summary_part, req_tokens, ref_opt)) =
            extract_explicit_dependency_phrase(&clause.excerpt)
        {
            if let Some(ref_id) = &ref_opt
                && seen_refs.contains(ref_id)
                && req_tokens.is_empty()
            {
                continue;
            }
            if let Some(ref_id) = &ref_opt {
                seen_refs.insert(ref_id.clone());
            }
            let core = capability_core(&req_tokens);
            if (core.len() >= 2 || ref_opt.is_some()) && !is_duplicate_core(&seen_cores, &core) {
                if !core.is_empty() {
                    seen_cores.push(core.clone());
                }
                out.push(build_req_from_clause(
                    RequirementOrigin::ExplicitDependencyClause,
                    source_id,
                    clause,
                    &summary_part,
                    core,
                    ref_opt,
                    default_runtimes,
                    default_targets,
                    default_version,
                ));
                continue;
            }
        }

        // Stage consumption: `Integrate` or `Verify` task consuming a concrete capability object.
        if matches!(
            clause.field,
            SectionField::Title | SectionField::Outcome | SectionField::Scope
        ) && matches!(
            clause.tokens.stage,
            VerbStage::Integrate | VerbStage::Verify
        ) && !clause.tokens.stage_object.is_empty()
        {
            let core = capability_core(&clause.tokens.stage_object);
            if core.len() >= 2 && !is_duplicate_core(&seen_cores, &core) {
                seen_cores.push(core.clone());
                out.push(build_req_from_clause(
                    RequirementOrigin::StageConsumption,
                    source_id,
                    clause,
                    &clause.excerpt,
                    core,
                    None,
                    default_runtimes,
                    default_targets,
                    default_version,
                ));
            }
        }
    }

    out
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal builder maps clause facets and inherited issue defaults into RequiredCapabilitySpec"
)]
fn build_req_from_clause(
    origin: RequirementOrigin,
    source_id: &str,
    clause: &AuditedClause,
    summary: &str,
    core_tokens: BTreeSet<String>,
    referenced_issue: Option<IssueRef>,
    default_runtimes: &BTreeSet<RuntimeProfile>,
    default_targets: &BTreeSet<DeliveryTarget>,
    default_version: Option<&str>,
) -> RequiredCapabilitySpec {
    let clause_runtimes = extract_runtime_profiles(summary);
    let runtimes = if !clause_runtimes.is_empty() {
        clause_runtimes
    } else if !clause.runtime_profiles.is_empty() {
        clause.runtime_profiles.clone()
    } else {
        default_runtimes.clone()
    };

    let clause_delivery = analyze_clause_tokens(summary).targets;
    let delivery = if !clause_delivery.is_empty() {
        clause_delivery
    } else if !clause.delivery_targets.is_empty() {
        clause.delivery_targets.clone()
    } else {
        default_targets.clone()
    };

    let version_pin = extract_version_pin(summary)
        .or_else(|| clause.version_pin.clone())
        .or_else(|| default_version.map(str::to_owned));

    let scope_hint = extract_scope_hint(summary)
        .or_else(|| referenced_issue.as_ref().map(|r| Repo::of(r).to_string()));

    RequiredCapabilitySpec {
        origin,
        summary: collapse_whitespace(summary),
        core_tokens,
        identifiers: extract_inline_identifiers(summary),
        scope_hint,
        runtime_profiles: runtimes,
        delivery_targets: delivery,
        version_pin,
        referenced_issue,
        location: EvidenceLocation {
            source: source_id.to_owned(),
            section: clause.field.as_str().to_owned(),
            line: Some(clause.line),
            excerpt: clause.excerpt.clone(),
        },
    }
}

fn is_duplicate_core(existing: &[BTreeSet<String>], candidate: &BTreeSet<String>) -> bool {
    !candidate.is_empty()
        && existing
            .iter()
            .any(|prev| prev == candidate || candidate.is_subset(prev))
}

/// Format delivery and runtime qualifiers into a canonical target string (or `"any"`).
#[must_use]
pub fn format_target_label(
    delivery_targets: &BTreeSet<DeliveryTarget>,
    runtime_profiles: &BTreeSet<RuntimeProfile>,
) -> String {
    let mut parts = Vec::new();
    for target in delivery_targets {
        match target {
            DeliveryTarget::ClientOrDistribution => parts.push("client"),
            DeliveryTarget::DemoOrPrototype => parts.push("demo"),
        }
    }
    for profile in runtime_profiles {
        parts.push(profile.as_str());
    }
    parts.sort_unstable();
    parts.dedup();
    if parts.is_empty() {
        "any".to_owned()
    } else {
        parts.join("+")
    }
}

/// Extract explicit runtime profile keywords from prose.
#[must_use]
pub fn extract_runtime_profiles(text: &str) -> BTreeSet<RuntimeProfile> {
    let mut out = BTreeSet::new();
    for raw in text.split(|ch: char| !ch.is_alphanumeric() && ch != '-' && ch != '_') {
        let lower = raw.to_ascii_lowercase();
        match lower.as_str() {
            "browser" | "browsers" | "dom" | "canvas" | "canvas2d" | "web" => {
                out.insert(RuntimeProfile::Browser);
            }
            "native" | "stdio" | "cli" => {
                out.insert(RuntimeProfile::Native);
            }
            "linux" | "seccomp" | "epoll" | "landlock" => {
                out.insert(RuntimeProfile::Linux);
            }
            "macos" | "darwin" | "seatbelt" => {
                out.insert(RuntimeProfile::Macos);
            }
            "windows" | "win32" => {
                out.insert(RuntimeProfile::Windows);
            }
            "wasm" | "wasm32" | "wasm32-unknown-unknown" | "webassembly" => {
                out.insert(RuntimeProfile::Wasm);
            }
            _ => {}
        }
    }
    // Note: `"zero-node"` / `"zero node"` negates Node, not browser; if `"without browser"` or
    // `"no browser"` appears, remove negated runtime profile.
    let lower_all = text.to_ascii_lowercase();
    for (neg, prof) in [
        ("no browser", RuntimeProfile::Browser),
        ("without browser", RuntimeProfile::Browser),
        ("non-browser", RuntimeProfile::Browser),
        ("no native", RuntimeProfile::Native),
        ("without native", RuntimeProfile::Native),
        ("rather than compiling", RuntimeProfile::Wasm),
        ("zero extra wasm", RuntimeProfile::Wasm),
    ] {
        if lower_all.contains(neg) {
            out.remove(&prof);
        }
    }
    out
}

/// Extract an explicit version or revision pin (`v2`, `1.2.0`, `@d1701c13`, `schema/2`).
#[must_use]
pub fn extract_version_pin(text: &str) -> Option<String> {
    for raw in text.split_whitespace() {
        let cleaned = raw.trim_matches(|ch: char| {
            matches!(
                ch,
                '`' | ',' | '.' | ';' | ':' | '(' | ')' | '[' | ']' | '"' | '\''
            )
        });
        let lower = cleaned.to_ascii_lowercase();
        if lower.contains('#') {
            continue;
        }
        if let Some((_, rev)) = lower.split_once('@')
            && rev.len() >= 7
            && rev
                .chars()
                .all(|c| c.is_ascii_hexdigit() || c.is_ascii_digit() || c == '.' || c == '-')
        {
            return Some(rev.get(..8).unwrap_or(rev).to_owned());
        }
        if let Some(rest) = lower.strip_prefix('v')
            && !rest.is_empty()
            && rest.chars().next().is_some_and(|c| c.is_ascii_digit())
            && rest
                .chars()
                .all(|c| c.is_ascii_digit() || c == '.' || c == '-' || c.is_ascii_alphabetic())
        {
            return Some(lower);
        }
        if lower.split('.').count() == 3
            && lower
                .split('.')
                .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
        {
            return Some(lower);
        }
    }
    None
}

fn extract_scope_hint(text: &str) -> Option<String> {
    for raw in text.split_whitespace() {
        let cleaned = raw.trim_matches(|ch: char| {
            matches!(
                ch,
                '`' | ',' | '.' | ';' | ':' | '(' | ')' | '[' | ']' | '"' | '\''
            )
        });
        if cleaned.starts_with('@') && cleaned.contains('/') && !cleaned.contains('#') {
            return Some(cleaned.to_ascii_lowercase());
        }
    }
    None
}

fn extract_inline_identifiers(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut inside = false;
    let mut buf = String::new();
    for ch in text.chars() {
        if ch == '`' {
            if inside {
                let trimmed = buf.trim().to_ascii_lowercase();
                if trimmed.len() >= 3 && !trimmed.contains(' ') && !trimmed.contains('#') {
                    out.insert(trimmed);
                }
                buf.clear();
            }
            inside = !inside;
        } else if inside {
            buf.push(ch);
        }
    }
    out
}

fn build_audited_clause(
    field: SectionField,
    line: usize,
    is_list_item: bool,
    raw_text: &str,
) -> AuditedClause {
    let excerpt = collapse_whitespace(raw_text);
    let tokens = analyze_clause_tokens(&excerpt);
    let identifiers = extract_inline_identifiers(&excerpt);
    let runtime_profiles = extract_runtime_profiles(&excerpt);
    let delivery_targets = tokens.targets.clone();
    let version_pin = extract_version_pin(&excerpt);
    let lower = excerpt.to_ascii_lowercase();
    let explicit_unavailable = (lower.contains("unavailable")
        || lower.contains("not yet implemented")
        || lower.contains("unimplemented")
        || lower.contains("remains stubbed")
        || lower.contains("stub only")
        || lower.contains("deferred without delivery")
        || lower.contains("shipped without"))
        && !lower.contains("report unavailable")
        && !lower.contains("reports unavailable");
    let explicit_independent = lower.contains("independently")
        || lower.contains("independent of")
        || lower.contains("does not block")
        || lower.contains("without waiting for")
        || lower.contains("are separate work")
        || lower.contains("is separate work");

    AuditedClause {
        field,
        line,
        is_list_item,
        excerpt,
        tokens,
        identifiers,
        runtime_profiles,
        delivery_targets,
        version_pin,
        explicit_unavailable,
        explicit_independent,
    }
}

fn parse_numbered_markdown_clauses(body: &str) -> Vec<AuditedClause> {
    let line_starts = compute_line_starts(body);
    let mut out = Vec::new();
    let mut current_field = SectionField::Body;
    let mut in_heading = false;
    let mut heading_level = HeadingLevel::H2;
    let mut heading_buf = String::new();
    let mut in_code_block = false;
    let mut skip_yaml_frontmatter = true;
    let mut item_stack: Vec<(usize, String)> = Vec::new();
    let mut para_buf: Option<(usize, String)> = None;

    for (event, range) in Parser::new(body).into_offset_iter() {
        if out.len() >= MAX_AUDITED_CLAUSES {
            break;
        }
        let line = line_of_offset(&line_starts, range.start);
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                in_code_block = true;
                let is_yaml = matches!(
                    kind,
                    CodeBlockKind::Fenced(ref lang) if lang.trim().eq_ignore_ascii_case("yaml")
                );
                if is_yaml && skip_yaml_frontmatter {
                    skip_yaml_frontmatter = false;
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                in_code_block = false;
            }
            Event::Start(Tag::Heading { level, .. }) => {
                flush_numbered_para(&mut para_buf, current_field, &mut out);
                in_heading = true;
                heading_level = level;
                heading_buf.clear();
            }
            Event::End(TagEnd::Heading(_)) => {
                in_heading = false;
                if heading_level <= HeadingLevel::H2 {
                    current_field = SectionField::from_heading(&heading_buf);
                }
                heading_buf.clear();
            }
            Event::Start(Tag::Item) => {
                flush_numbered_para(&mut para_buf, current_field, &mut out);
                item_stack.push((line, String::new()));
            }
            Event::End(TagEnd::Item) => {
                if let Some((item_line, item_text)) = item_stack.pop() {
                    push_numbered_clauses(current_field, item_line, true, &item_text, &mut out);
                }
            }
            Event::Start(Tag::Paragraph) => {
                if item_stack.is_empty() {
                    para_buf = Some((line, String::new()));
                } else if let Some((_, top)) = item_stack.last_mut()
                    && !top.is_empty()
                {
                    top.push(' ');
                }
            }
            Event::End(TagEnd::Paragraph) => {
                if item_stack.is_empty() {
                    flush_numbered_para(&mut para_buf, current_field, &mut out);
                }
            }
            Event::Text(text) if !in_code_block => {
                skip_yaml_frontmatter = false;
                if in_heading {
                    heading_buf.push_str(&text);
                } else if let Some((_, top)) = item_stack.last_mut() {
                    top.push_str(&text);
                } else if let Some((_, buf)) = &mut para_buf {
                    buf.push_str(&text);
                }
            }
            Event::Code(code) if !in_code_block => {
                let wrapped = format!("`{code}`");
                if in_heading {
                    heading_buf.push_str(&code);
                } else if let Some((_, top)) = item_stack.last_mut() {
                    top.push_str(&wrapped);
                } else if let Some((_, buf)) = &mut para_buf {
                    buf.push_str(&wrapped);
                }
            }
            Event::SoftBreak | Event::HardBreak if !in_code_block => {
                if let Some((_, top)) = item_stack.last_mut() {
                    top.push(' ');
                } else if let Some((_, buf)) = &mut para_buf {
                    buf.push(' ');
                }
            }
            _ => {}
        }
    }
    flush_numbered_para(&mut para_buf, current_field, &mut out);
    out
}

fn flush_numbered_para(
    para_buf: &mut Option<(usize, String)>,
    field: SectionField,
    out: &mut Vec<AuditedClause>,
) {
    if let Some((line, text)) = para_buf.take() {
        push_numbered_clauses(field, line, false, &text, out);
    }
}

fn push_numbered_clauses(
    field: SectionField,
    line: usize,
    is_list_item: bool,
    raw: &str,
    out: &mut Vec<AuditedClause>,
) {
    let trimmed = strip_checkbox(raw.trim());
    if trimmed.is_empty() {
        return;
    }
    if is_list_item {
        if out.len() < MAX_AUDITED_CLAUSES {
            out.push(build_audited_clause(field, line, true, trimmed));
        }
        return;
    }
    for sentence in split_sentences(trimmed) {
        if out.len() >= MAX_AUDITED_CLAUSES {
            break;
        }
        if !sentence.is_empty() {
            out.push(build_audited_clause(field, line, false, sentence));
        }
    }
}

fn strip_checkbox(text: &str) -> &str {
    for prefix in ["[ ] ", "[x] ", "[X] "] {
        if let Some(rest) = text.strip_prefix(prefix) {
            return rest.trim_start();
        }
    }
    text
}

fn split_sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut start = 0usize;
    let mut idx = 0usize;
    while idx < bytes.len() {
        if matches!(bytes.get(idx), Some(b'.' | b'!' | b'?'))
            && bytes
                .get(idx.saturating_add(1))
                .is_some_and(u8::is_ascii_whitespace)
            && bytes
                .get(idx.saturating_add(2))
                .is_some_and(u8::is_ascii_uppercase)
        {
            let end = idx.saturating_add(1);
            if let Some(slice) = text.get(start..end) {
                out.push(slice.trim());
            }
            start = idx.saturating_add(2);
        }
        idx = idx.saturating_add(1);
    }
    if let Some(tail) = text.get(start..)
        && !tail.trim().is_empty()
    {
        out.push(tail.trim());
    }
    out
}

fn compute_line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0usize];
    for (idx, byte) in text.bytes().enumerate() {
        if byte == b'\n' {
            starts.push(idx.saturating_add(1));
        }
    }
    starts
}

fn line_of_offset(line_starts: &[usize], offset: usize) -> usize {
    match line_starts.binary_search(&offset) {
        Ok(idx) => idx.saturating_add(1),
        Err(idx) => idx.max(1),
    }
}

fn find_frontmatter_key_line(body: &str, key: &str) -> Option<usize> {
    for (idx, line) in body.lines().enumerate() {
        if line.trim_start().starts_with(key) {
            return Some(idx.saturating_add(1));
        }
    }
    None
}

fn collapse_whitespace(raw: &str) -> String {
    let mut out = String::new();
    for word in raw.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
        if out.chars().count() >= 200 {
            break;
        }
    }
    out
}

fn is_no_prerequisite_placeholder(text: &str) -> bool {
    let normalized = text
        .trim()
        .trim_end_matches('.')
        .trim()
        .to_ascii_lowercase();
    matches!(
        normalized.as_str(),
        "none"
            | "none established"
            | "no prerequisites"
            | "no prerequisite"
            | "n/a"
            | "not applicable"
            | "no blockers"
    )
}

fn is_editorial_directive_without_capability(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.starts_with("stop if ")
        || lower.starts_with("identify the missing ")
        || lower.starts_with("record a replayable ")
}

fn first_issue_ref(text: &str) -> Option<IssueRef> {
    for raw in text.split_whitespace() {
        let candidate = raw.trim_matches(|ch: char| {
            matches!(
                ch,
                '`' | ',' | '.' | ';' | ':' | '(' | ')' | '[' | ']' | '"' | '\''
            )
        });
        if let Some(parsed) = IssueRef::parse(candidate) {
            return Some(parsed);
        }
    }
    None
}

fn extract_explicit_dependency_phrase(
    excerpt: &str,
) -> Option<(String, BTreeSet<String>, Option<IssueRef>)> {
    let lower = excerpt.to_ascii_lowercase();
    if lower.len() != excerpt.len() {
        return None;
    }
    for marker in [
        " is required before ",
        " are required before ",
        " must land before ",
        " must close before ",
        " must exist before ",
    ] {
        if let Some(idx) = lower.find(marker) {
            let pred = excerpt.get(..idx)?.trim();
            let tokens = analyze_clause_tokens(pred).constructive;
            let issue_ref = first_issue_ref(pred);
            if !tokens.is_empty() || issue_ref.is_some() {
                return Some((pred.to_owned(), tokens, issue_ref));
            }
        }
    }

    for marker in [
        "requires ",
        "depends on ",
        "relies on ",
        "blocked by ",
        "waits until ",
        "cannot pass until ",
        "until the fix for ",
        "wired to ",
    ] {
        if let Some(idx) = lower.find(marker) {
            let start = idx.saturating_add(marker.len());
            let tail = excerpt.get(start..)?.trim();
            let tail_lower = tail.to_ascii_lowercase();
            let cut = [" before ", " so that ", " and emit "]
                .into_iter()
                .filter_map(|stop| tail_lower.find(stop))
                .min()
                .unwrap_or(tail.len());
            let pred = tail.get(..cut)?.trim();
            let tokens = analyze_clause_tokens(pred).constructive;
            let issue_ref = first_issue_ref(pred);
            if !tokens.is_empty() || issue_ref.is_some() {
                return Some((pred.to_owned(), tokens, issue_ref));
            }
        }
    }
    None
}

pub fn capability_core(tokens: &BTreeSet<String>) -> BTreeSet<String> {
    tokens
        .iter()
        .filter(|tok| {
            !matches!(
                tok.as_str(),
                "suppli"
                    | "implement"
                    | "creat"
                    | "build"
                    | "built"
                    | "defin"
                    | "establish"
                    | "add"
                    | "prerequisit"
                    | "requir"
                    | "depend"
                    | "need"
                    | "present"
                    | "befor"
                    | "using"
                    | "client"
                    | "distribut"
                    | "distribution"
                    | "product"
                    | "production"
                    | "custom"
                    | "customer"
                    | "release"
                    | "releas"
                    | "demo"
                    | "prototyp"
                    | "prototype"
                    | "mock"
                    | "spike"
                    | "stag"
                    | "staging"
                    | "prove"
                    | "proof"
                    | "internal"
                    | "intern"
                    | "browser"
                    | "nativ"
                    | "native"
                    | "linux"
                    | "seccomp"
                    | "maco"
                    | "macos"
                    | "darwin"
                    | "seatbelt"
                    | "window"
                    | "windows"
                    | "wasm"
                    | "wasm32"
            )
        })
        .cloned()
        .collect()
}
