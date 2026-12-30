//! Markdown section parsing, explicit `IssueRef` scanning, reversed-order
//! dependency phrase splitting, and capability profile extraction
//! (`taskalisk/taskalisk#664`).
//!
//! This module owns parsing an untrusted `title` and Markdown `body` into an
//! [`IssueEvidenceProfile`]. All text is processed strictly as inert data with
//! bounded clause and reference counts.

use std::collections::{BTreeMap, BTreeSet};

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Parser, Tag, TagEnd};

use crate::carrier::{Parse, Value as CarrierValue, parse};
use crate::reference::IssueRef;

use super::tokens::{
    ClauseTokens, analyze_clause_tokens, clean_snippet, extract_contract_identifiers,
};
use super::{ActionPolarity, DeliveryTarget, SectionField, VerbStage};

/// Maximum clauses extracted per document to bound worst-case comparison cost.
const MAX_CLAUSES_PER_DOCUMENT: usize = 64;

/// Role of an explicit `owner/repo#N` reference found in an issue document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ReferenceRole {
    /// Frontmatter `.blocked_by` entry.
    FrontmatterBlockedBy,
    /// Prose prerequisite (`Prerequisites` section or `"requires owner/repo#N"`).
    Prerequisite,
    /// Prose dependent (`"blocks owner/repo#N"` or `"required before owner/repo#N"`).
    Dependent,
    /// Mentioned inside `## Out of scope` (explicit boundary exclusion).
    Exclusion,
    /// Neutral contextual mention without directional cues.
    Context,
}

/// One explicit `owner/repo#N` reference observed in a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExplicitReference {
    /// Parsed `owner/repo#N` reference as written.
    pub target: IssueRef,
    /// Source section where the reference appeared.
    pub field: SectionField,
    /// Inferred syntactic role of the reference.
    pub role: ReferenceRole,
    /// Bounded single-line snippet where the reference occurred.
    pub snippet: String,
}

/// One extracted prose clause from a structured section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilityClause {
    /// Section owning this clause.
    pub field: SectionField,
    /// Whether this clause came from a Markdown list item (`- [ ] ...`).
    pub is_list_item: bool,
    /// Cleaned, bounded single-line text of the clause.
    pub snippet: String,
    /// Lexical, polarity, stage, and qualifier analysis.
    pub tokens: ClauseTokens,
    /// Exact inline-code or versioned contract identifiers in this clause.
    pub identifiers: BTreeSet<String>,
}

/// An explicit ordering statement `"<predecessor> before <successor>"` or
/// `"<successor> requires <predecessor>"` extracted from a clause.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderedClausePair {
    /// Section where the ordering clause appeared.
    pub field: SectionField,
    /// Bounded full-clause snippet.
    pub snippet: String,
    /// Normalized capability tokens that must hold FIRST (producer side).
    pub predecessor_tokens: BTreeSet<String>,
    /// Normalized capability tokens that depend on `predecessor_tokens` (consumer side).
    pub successor_tokens: BTreeSet<String>,
    /// Whether the clause used reversed/passive wording (`"X is required before Y"`).
    pub is_reversed_wording: bool,
}

/// Complete normalized evidence extracted from one draft or existing issue.
///
/// Designed for reuse by both `taskalisk create` preflight (`#664`) and
/// backlog-wide missing-prerequisite capability auditing (`#667`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueEvidenceProfile {
    /// Cleaned title snippet.
    pub title: String,
    /// Declared `.blocked_by` references from `issue-dag` frontmatter, when readable.
    pub declared_blocked_by: Vec<IssueRef>,
    /// All clauses indexed by [`SectionField`].
    pub clauses_by_field: BTreeMap<SectionField, Vec<CapabilityClause>>,
    /// Clauses describing what this issue promises or supplies (`Title`, `Outcome`,
    /// `Scope`, `Acceptance`, `ContractsTouched`, or `Body` when unmodeled).
    pub supplied_clauses: Vec<CapabilityClause>,
    /// Clauses describing prerequisites this issue requires (`Prerequisites`
    /// plus consumer/integration/verification clauses).
    pub required_clauses: Vec<CapabilityClause>,
    /// Ordered `<predecessor> -> <successor>` pairs split out of clauses.
    pub ordered_pairs: Vec<OrderedClausePair>,
    /// Clauses from `## Out of scope`.
    pub excluded_clauses: Vec<CapabilityClause>,
    /// Checkable acceptance and scope items (used to report `uncovered` items on duplicates).
    pub checkable_clauses: Vec<CapabilityClause>,
    /// Explicit `owner/repo#N` references found in frontmatter or prose.
    pub explicit_references: Vec<ExplicitReference>,
    /// Union of constructive supplied tokens from `Title` and `Outcome` (or `Body` if unmodeled).
    pub primary_outcome_tokens: BTreeSet<String>,
    /// Union of negated tokens across `Title`, `Outcome`, `Scope`, and `Acceptance`.
    pub negated_tokens: BTreeSet<String>,
    /// Primary verb stage of the issue (`Title` / `Outcome`).
    pub primary_stage: VerbStage,
    /// Delivery target qualifiers in `Title` / `Outcome` / `Acceptance`.
    pub delivery_targets: BTreeSet<DeliveryTarget>,
    /// Contract identifiers across `Contracts touched`, `Scope`, `Acceptance`, and `Outcome`.
    pub contract_identifiers: BTreeSet<String>,
    /// All constructive content tokens outside `Out of scope` (for corpus IDF).
    pub all_content_tokens: BTreeSet<String>,
}

/// Parse an issue's `title` and `body` as inert data into an [`IssueEvidenceProfile`].
#[must_use]
pub fn extract_issue_evidence(title: &str, body: &str) -> IssueEvidenceProfile {
    let declared_blocked_by = extract_frontmatter_blocked_by(body);
    let mut explicit_references: Vec<ExplicitReference> = declared_blocked_by
        .iter()
        .map(|target| ExplicitReference {
            target: target.clone(),
            field: SectionField::FrontmatterBlockedBy,
            role: ReferenceRole::FrontmatterBlockedBy,
            snippet: format!(".blocked_by: {target}"),
        })
        .collect();

    let mut clauses_by_field: BTreeMap<SectionField, Vec<CapabilityClause>> = BTreeMap::new();
    let title_clean = clean_snippet(title);
    if !title_clean.is_empty() {
        let title_clause = build_clause(SectionField::Title, false, &title_clean);
        scan_clause_references(SectionField::Title, &title_clean, &mut explicit_references);
        clauses_by_field
            .entry(SectionField::Title)
            .or_default()
            .push(title_clause);
    }

    for raw_clause in parse_markdown_clauses(body) {
        scan_clause_references(raw_clause.field, &raw_clause.text, &mut explicit_references);
        let clause = build_clause(raw_clause.field, raw_clause.is_list_item, &raw_clause.text);
        if !clause.tokens.all_tokens.is_empty() || !clause.identifiers.is_empty() {
            clauses_by_field
                .entry(raw_clause.field)
                .or_default()
                .push(clause);
        }
    }

    assemble_profile(
        title_clean,
        declared_blocked_by,
        clauses_by_field,
        explicit_references,
    )
}

struct RawMarkdownClause {
    field: SectionField,
    is_list_item: bool,
    text: String,
}

fn parse_markdown_clauses(body: &str) -> Vec<RawMarkdownClause> {
    let mut out = Vec::new();
    let mut current_field = SectionField::Body;
    let mut in_heading = false;
    let mut heading_level = HeadingLevel::H2;
    let mut heading_buf = String::new();
    let mut in_code_block = false;
    let mut skip_yaml_frontmatter = true;
    let mut item_stack: Vec<String> = Vec::new();
    let mut para_buf: Option<String> = None;

    for event in Parser::new(body) {
        if out.len() >= MAX_CLAUSES_PER_DOCUMENT {
            break;
        }
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                in_code_block = true;
                let is_yaml = matches!(
                    kind,
                    CodeBlockKind::Fenced(ref lang)
                        if lang.trim().eq_ignore_ascii_case("yaml")
                );
                if is_yaml && skip_yaml_frontmatter {
                    skip_yaml_frontmatter = false;
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                in_code_block = false;
            }
            Event::Start(Tag::Heading { level, .. }) => {
                flush_paragraph(&mut para_buf, current_field, &mut out);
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
                flush_paragraph(&mut para_buf, current_field, &mut out);
                item_stack.push(String::new());
            }
            Event::End(TagEnd::Item) => {
                if let Some(item_text) = item_stack.pop() {
                    push_split_clauses(current_field, true, &item_text, &mut out);
                }
            }
            Event::Start(Tag::Paragraph) => {
                if item_stack.is_empty() {
                    para_buf = Some(String::new());
                } else if let Some(top) = item_stack.last_mut()
                    && !top.is_empty()
                {
                    top.push(' ');
                }
            }
            Event::End(TagEnd::Paragraph) => {
                if item_stack.is_empty() {
                    flush_paragraph(&mut para_buf, current_field, &mut out);
                }
            }
            Event::Text(text) if !in_code_block => {
                skip_yaml_frontmatter = false;
                if in_heading {
                    heading_buf.push_str(&text);
                } else if let Some(top) = item_stack.last_mut() {
                    top.push_str(&text);
                } else if let Some(buf) = &mut para_buf {
                    buf.push_str(&text);
                }
            }
            Event::Code(code) if !in_code_block => {
                let wrapped = format!("`{code}`");
                if in_heading {
                    heading_buf.push_str(&code);
                } else if let Some(top) = item_stack.last_mut() {
                    top.push_str(&wrapped);
                } else if let Some(buf) = &mut para_buf {
                    buf.push_str(&wrapped);
                }
            }
            Event::SoftBreak | Event::HardBreak if !in_code_block => {
                if let Some(top) = item_stack.last_mut() {
                    top.push(' ');
                } else if let Some(buf) = &mut para_buf {
                    buf.push(' ');
                }
            }
            _ => {}
        }
    }
    flush_paragraph(&mut para_buf, current_field, &mut out);
    out
}

fn flush_paragraph(
    para_buf: &mut Option<String>,
    field: SectionField,
    out: &mut Vec<RawMarkdownClause>,
) {
    if let Some(text) = para_buf.take() {
        push_split_clauses(field, false, &text, out);
    }
}

fn push_split_clauses(
    field: SectionField,
    is_list_item: bool,
    raw: &str,
    out: &mut Vec<RawMarkdownClause>,
) {
    let trimmed = strip_task_checkbox(raw.trim());
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return;
    }
    if is_list_item {
        let cleaned = clean_snippet(trimmed);
        if !cleaned.is_empty() && out.len() < MAX_CLAUSES_PER_DOCUMENT {
            out.push(RawMarkdownClause {
                field,
                is_list_item: true,
                text: cleaned,
            });
        }
        return;
    }
    for sentence in split_prose_sentences(trimmed) {
        if out.len() >= MAX_CLAUSES_PER_DOCUMENT {
            break;
        }
        let cleaned = clean_snippet(sentence);
        if !cleaned.is_empty() && !cleaned.eq_ignore_ascii_case("none") {
            out.push(RawMarkdownClause {
                field,
                is_list_item: false,
                text: cleaned,
            });
        }
    }
}

fn strip_task_checkbox(text: &str) -> &str {
    for prefix in ["[ ] ", "[x] ", "[X] "] {
        if let Some(rest) = text.strip_prefix(prefix) {
            return rest.trim_start();
        }
    }
    text
}

fn split_prose_sentences(text: &str) -> Vec<&str> {
    let mut sentences = Vec::new();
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
            if let Some(part) = text.get(start..end) {
                sentences.push(part.trim());
            }
            start = idx.saturating_add(2);
        }
        idx = idx.saturating_add(1);
    }
    if let Some(tail) = text.get(start..)
        && !tail.trim().is_empty()
    {
        sentences.push(tail.trim());
    }
    sentences
}

fn build_clause(field: SectionField, is_list_item: bool, text: &str) -> CapabilityClause {
    CapabilityClause {
        field,
        is_list_item,
        snippet: clean_snippet(text),
        tokens: analyze_clause_tokens(text),
        identifiers: extract_contract_identifiers(text),
    }
}

fn extract_frontmatter_blocked_by(body: &str) -> Vec<IssueRef> {
    let Parse::Block(block) = parse(body) else {
        return Vec::new();
    };
    let Some(value) = block.value(".blocked_by") else {
        return Vec::new();
    };
    let mut refs = Vec::new();
    match value {
        CarrierValue::String(single) => {
            if let Some(parsed) = IssueRef::parse(single) {
                refs.push(parsed);
            }
        }
        CarrierValue::List(items) => {
            for item in items {
                if let Some(parsed) = IssueRef::parse(item) {
                    refs.push(parsed);
                }
            }
        }
        CarrierValue::Integer(_) => {}
    }
    refs
}

fn scan_clause_references(
    field: SectionField,
    clause_text: &str,
    out: &mut Vec<ExplicitReference>,
) {
    let lower = clause_text.to_ascii_lowercase();
    for raw_token in clause_text.split_whitespace() {
        let candidate = raw_token.trim_matches(|ch: char| {
            matches!(
                ch,
                '`' | ',' | '.' | ';' | ':' | '(' | ')' | '[' | ']' | '"' | '\''
            )
        });
        let Some(target) = IssueRef::parse(candidate) else {
            continue;
        };
        let role = classify_reference_role(field, &lower, &target.to_string().to_ascii_lowercase());
        out.push(ExplicitReference {
            target,
            field,
            role,
            snippet: clean_snippet(clause_text),
        });
    }
}

fn classify_reference_role(
    field: SectionField,
    lower_clause: &str,
    lower_ref: &str,
) -> ReferenceRole {
    if field == SectionField::OutOfScope {
        return ReferenceRole::Exclusion;
    }
    if field == SectionField::Prerequisites {
        return ReferenceRole::Prerequisite;
    }
    if let Some(pos) = lower_clause.find(lower_ref) {
        let before = lower_clause.get(..pos).unwrap_or_default();
        let after = lower_clause
            .get(pos.saturating_add(lower_ref.len())..)
            .unwrap_or_default();
        if before.contains("required before")
            || before.contains("required by")
            || before.contains("needed by")
            || before.contains("needed for")
            || before.contains("blocks ")
            || before.contains("unblocks ")
        {
            return ReferenceRole::Dependent;
        }
        if before.contains("requires ")
            || before.contains("depends on")
            || before.contains("blocked by")
            || before.contains("after ")
            || before.contains("supplied by")
            || before.contains("provided by")
            || after.contains("supplies ")
            || after.contains("provides ")
            || after.contains("is required before")
            || after.contains("must land before")
        {
            return ReferenceRole::Prerequisite;
        }
    }
    ReferenceRole::Context
}

/// Split explicit ordering clauses into `(predecessor_tokens, successor_tokens)`.
///
/// Handles both active consumer wording (`"<Y> requires <X>"`, `"<Y> once <X>"`,
/// `"<Y> until <X>"`) and reversed passive producer-first wording
/// (`"<X> is required before <Y>"`, `"<X> must land before <Y>"`,
/// `"<X> is needed by <Y>"`).
fn extract_ordered_clause_pair(field: SectionField, snippet: &str) -> Option<OrderedClausePair> {
    if field == SectionField::OutOfScope {
        return None;
    }
    let lower = snippet.to_ascii_lowercase();
    for marker in [
        " is required before ",
        " are required before ",
        " must land before ",
        " must close before ",
        " must exist before ",
        " is required by ",
        " is needed by ",
        " is needed for ",
    ] {
        if let Some((left, right)) = split_case_insensitive(snippet, &lower, marker) {
            let pred = analyze_clause_tokens(left).constructive;
            let succ = analyze_clause_tokens(right).constructive;
            if !pred.is_empty() {
                return Some(OrderedClausePair {
                    field,
                    snippet: snippet.to_owned(),
                    predecessor_tokens: pred,
                    successor_tokens: succ,
                    is_reversed_wording: true,
                });
            }
        }
    }

    for marker in [
        " requires ",
        " depends on ",
        " relies on ",
        " waits until ",
        " wait until ",
        " cannot pass until ",
        " once ",
    ] {
        if let Some((left, right)) = split_case_insensitive(snippet, &lower, marker) {
            let succ = analyze_clause_tokens(left).constructive;
            // If the right-hand side also says `"before <Z>"`, strip `<Z>` from predecessor.
            let right_lower = right.to_ascii_lowercase();
            let (pred_part, extra_succ) =
                split_case_insensitive(right, &right_lower, " before ").unwrap_or((right, ""));
            let pred = analyze_clause_tokens(pred_part).constructive;
            let mut combined_succ = succ;
            if !extra_succ.is_empty() {
                combined_succ.extend(analyze_clause_tokens(extra_succ).constructive);
            }
            if !pred.is_empty() {
                return Some(OrderedClausePair {
                    field,
                    snippet: snippet.to_owned(),
                    predecessor_tokens: pred,
                    successor_tokens: combined_succ,
                    is_reversed_wording: false,
                });
            }
        }
    }
    None
}

fn split_case_insensitive<'a>(
    original: &'a str,
    lower: &str,
    marker: &str,
) -> Option<(&'a str, &'a str)> {
    // Only split when ASCII byte lengths match 1:1.
    if original.len() != lower.len() {
        return None;
    }
    let idx = lower.find(marker)?;
    let left = original.get(..idx)?;
    let right = original.get(idx.saturating_add(marker.len())..)?;
    Some((left, right))
}

#[expect(
    clippy::too_many_lines,
    reason = "aggregates per-section clauses into primary outcome, supplied, required, checkable, and excluded sets in one pass"
)]
fn assemble_profile(
    title: String,
    declared_blocked_by: Vec<IssueRef>,
    clauses_by_field: BTreeMap<SectionField, Vec<CapabilityClause>>,
    explicit_references: Vec<ExplicitReference>,
) -> IssueEvidenceProfile {
    let mut supplied_clauses = Vec::new();
    let mut required_clauses = Vec::new();
    let mut ordered_pairs = Vec::new();
    let mut excluded_clauses = Vec::new();
    let mut checkable_clauses = Vec::new();
    let mut primary_outcome_tokens = BTreeSet::new();
    let mut negated_tokens = BTreeSet::new();
    let mut delivery_targets = BTreeSet::new();
    let mut contract_identifiers = BTreeSet::new();
    let mut all_content_tokens = BTreeSet::new();

    let has_structured_outcome = clauses_by_field.contains_key(&SectionField::Outcome);

    for (&field, clauses) in &clauses_by_field {
        for clause in clauses {
            if field == SectionField::OutOfScope {
                excluded_clauses.push(clause.clone());
                continue;
            }
            all_content_tokens.extend(clause.tokens.constructive.iter().cloned());
            if matches!(
                field,
                SectionField::Title
                    | SectionField::Outcome
                    | SectionField::Scope
                    | SectionField::Acceptance
            ) {
                negated_tokens.extend(clause.tokens.negated.iter().cloned());
            }
            if matches!(
                field,
                SectionField::Title | SectionField::Outcome | SectionField::Acceptance
            ) {
                delivery_targets.extend(clause.tokens.targets.iter().copied());
            }
            if matches!(
                field,
                SectionField::ContractsTouched
                    | SectionField::Acceptance
                    | SectionField::Scope
                    | SectionField::Outcome
            ) {
                contract_identifiers.extend(clause.identifiers.iter().cloned());
            }

            if field == SectionField::Title
                || field == SectionField::Outcome
                || (!has_structured_outcome && field == SectionField::Body)
            {
                primary_outcome_tokens.extend(clause.tokens.constructive.iter().cloned());
            }

            if (matches!(
                field,
                SectionField::Title
                    | SectionField::Outcome
                    | SectionField::Scope
                    | SectionField::Acceptance
                    | SectionField::ContractsTouched
            ) || (!has_structured_outcome && field == SectionField::Body))
                && clause.tokens.polarity == ActionPolarity::Constructive
            {
                supplied_clauses.push(clause.clone());
            }

            if field == SectionField::Prerequisites {
                required_clauses.push(clause.clone());
            } else if matches!(
                clause.tokens.stage,
                VerbStage::Integrate | VerbStage::Verify
            ) && !clause.tokens.stage_object.is_empty()
            {
                let mut stage_req = clause.clone();
                stage_req
                    .tokens
                    .constructive
                    .clone_from(&clause.tokens.stage_object);
                required_clauses.push(stage_req);
            }

            if let Some(pair) = extract_ordered_clause_pair(field, &clause.snippet) {
                ordered_pairs.push(pair);
            }

            if field == SectionField::Acceptance
                || (field == SectionField::Scope && clause.is_list_item)
            {
                checkable_clauses.push(clause.clone());
            }
        }
    }

    let primary_stage = determine_primary_stage(&clauses_by_field);

    IssueEvidenceProfile {
        title,
        declared_blocked_by,
        clauses_by_field,
        supplied_clauses,
        required_clauses,
        ordered_pairs,
        excluded_clauses,
        checkable_clauses,
        explicit_references,
        primary_outcome_tokens,
        negated_tokens,
        primary_stage,
        delivery_targets,
        contract_identifiers,
        all_content_tokens,
    }
}

fn determine_primary_stage(
    clauses_by_field: &BTreeMap<SectionField, Vec<CapabilityClause>>,
) -> VerbStage {
    for field in [
        SectionField::Title,
        SectionField::Outcome,
        SectionField::Body,
    ] {
        if let Some(clauses) = clauses_by_field.get(&field) {
            for clause in clauses {
                if clause.tokens.stage != VerbStage::Neutral {
                    return clause.tokens.stage;
                }
            }
        }
    }
    VerbStage::Neutral
}
