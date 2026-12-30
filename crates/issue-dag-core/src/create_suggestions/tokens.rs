//! Deterministic lexical normalization, morphological stemming, polarity,
//! verb-stage classification, and integer IDF weighting for capability
//! matching (`taskalisk/taskalisk#664`).
//!
//! This module owns normalized token extraction and polarity-aware phrase
//! analysis over inert issue text. It uses checked integer weights only and
//! performs no floating-point arithmetic.

use std::collections::{BTreeMap, BTreeSet};

use super::{ActionPolarity, DeliveryTarget, VerbStage};

/// Maximum tokens retained from a single clause to bound work on large inputs.
pub(super) const MAX_TOKENS_PER_CLAUSE: usize = 96;

/// Maximum characters retained in an evidence snippet.
pub(super) const MAX_SNIPPET_CHARS: usize = 200;

/// Token frequencies across a document set for deterministic integer IDF
/// weighting without floating-point operations.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CorpusFrequency {
    total_documents: u32,
    document_counts: BTreeMap<String, u32>,
}

impl CorpusFrequency {
    /// Build a frequency table from a slice of token sets (one set per issue).
    #[must_use]
    pub fn from_document_sets(sets: &[BTreeSet<String>]) -> Self {
        let total_documents = u32::try_from(sets.len()).unwrap_or(u32::MAX);
        let mut document_counts: BTreeMap<String, u32> = BTreeMap::new();
        for set in sets {
            for token in set {
                let count = document_counts.entry(token.clone()).or_insert(0);
                *count = count.saturating_add(1);
            }
        }
        Self {
            total_documents,
            document_counts,
        }
    }

    /// Integer specificity weight (`100..=400`) of a normalized token.
    ///
    /// Rare technical tokens receive higher weight than words repeated across
    /// most issues in the repository.
    #[must_use]
    pub fn token_weight(&self, token: &str) -> u32 {
        let base: u32 = if token.contains('-') || token.contains('_') || token.contains('.') {
            280
        } else if token.chars().any(|ch| ch.is_ascii_digit()) {
            240
        } else {
            180
        };
        let total = self.total_documents.max(1);
        let seen = self.document_counts.get(token).copied().unwrap_or(0);
        if seen <= 1 {
            base.saturating_add(120)
        } else if seen.saturating_mul(3) <= total {
            base.saturating_add(60)
        } else if seen.saturating_mul(2) <= total {
            base
        } else {
            (base / 2).max(100)
        }
    }
}

/// Tokenized analysis of a single clause.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClauseTokens {
    /// Constructive (non-negated) normalized content tokens.
    pub constructive: BTreeSet<String>,
    /// Tokens falling inside a local negation or disabling span.
    pub negated: BTreeSet<String>,
    /// All content tokens (`constructive ∪ negated`).
    pub all_tokens: BTreeSet<String>,
    /// Overall clause polarity.
    pub polarity: ActionPolarity,
    /// Primary verb stage (`Supply`, `Integrate`, `Verify`, or `Neutral`).
    pub stage: VerbStage,
    /// Direct object tokens when `stage` is `Integrate` or `Verify`.
    pub stage_object: BTreeSet<String>,
    /// Delivery scope qualifiers (`DemoOrPrototype` vs `ClientOrDistribution`).
    pub targets: BTreeSet<DeliveryTarget>,
    /// Whether the clause carries explicit mutual-coupling vocabulary.
    pub has_coupling_cue: bool,
}

/// Trim whitespace, collapse internal runs of whitespace to single spaces, and
/// bound length to [`MAX_SNIPPET_CHARS`].
#[must_use]
pub fn clean_snippet(raw: &str) -> String {
    let mut collapsed = String::new();
    for word in raw.split_whitespace() {
        if !collapsed.is_empty() {
            collapsed.push(' ');
        }
        collapsed.push_str(word);
        if collapsed.chars().count() >= MAX_SNIPPET_CHARS {
            break;
        }
    }
    if collapsed.chars().count() > MAX_SNIPPET_CHARS {
        let mut truncated: String = collapsed.chars().take(MAX_SNIPPET_CHARS).collect();
        truncated.push_str("...");
        truncated
    } else {
        collapsed
    }
}

/// Analyze a prose clause into constructive/negated tokens, verb stage, and
/// delivery qualifiers.
#[must_use]
pub fn analyze_clause_tokens(text: &str) -> ClauseTokens {
    let raw_words = split_raw_words(text);
    let mut constructive = BTreeSet::new();
    let mut negated = BTreeSet::new();
    let mut targets = BTreeSet::new();
    let mut negation_budget: usize = 0;
    let mut stage = VerbStage::Neutral;
    let mut stage_collecting = false;
    let mut stage_object = BTreeSet::new();
    let mut has_coupling_cue = false;
    let mut saw_constructive_verb = false;
    let mut saw_restrictive_verb = false;

    for raw in raw_words.into_iter().take(MAX_TOKENS_PER_CLAUSE) {
        if is_clause_boundary(&raw) {
            negation_budget = 0;
            stage_collecting = false;
            continue;
        }
        let lower = trim_word_punctuation(&raw).to_ascii_lowercase();
        if lower.is_empty() {
            continue;
        }
        if is_coupling_word(&lower) {
            has_coupling_cue = true;
        }
        if let Some(target) = classify_delivery_target(&lower) {
            targets.insert(target);
        }
        if is_pure_negator(&lower) {
            negation_budget = 8;
            saw_restrictive_verb = true;
            continue;
        }
        if is_restrictive_verb(&lower) {
            negation_budget = 8;
            saw_restrictive_verb = true;
            stage_collecting = false;
            continue;
        }
        let mut is_stage_verb_token = false;
        if negation_budget == 0
            && stage == VerbStage::Neutral
            && let Some(detected) = classify_verb_stage(&lower)
        {
            stage = detected;
            saw_constructive_verb = true;
            if matches!(detected, VerbStage::Integrate | VerbStage::Verify) {
                stage_collecting = true;
                is_stage_verb_token = true;
            }
        }
        if !is_stage_verb_token && stage_collecting && is_object_terminator(&lower) {
            stage_collecting = false;
        }
        let Some(stem) = normalize_content_word(&lower) else {
            continue;
        };
        if negation_budget > 0 {
            negated.insert(stem);
            negation_budget = negation_budget.saturating_sub(1);
        } else {
            if stage_collecting && !is_stage_verb_token {
                stage_object.insert(stem.clone());
            }
            constructive.insert(stem);
        }
    }

    // If a token was negated anywhere in the clause, keep it exclusively in `negated`
    // unless it was already established before a conjugated negation.
    let mut all_tokens = constructive.clone();
    all_tokens.extend(negated.iter().cloned());

    let polarity = if saw_restrictive_verb && (!saw_constructive_verb || constructive.is_empty()) {
        ActionPolarity::Restrictive
    } else {
        ActionPolarity::Constructive
    };

    ClauseTokens {
        constructive,
        negated,
        all_tokens,
        polarity,
        stage,
        stage_object,
        targets,
        has_coupling_cue,
    }
}

/// Extract backticked inline code identifiers and explicit versioned contract
/// tokens (such as `lease-frame-v2` or `session.handshake/1`) from raw text.
#[must_use]
pub fn extract_contract_identifiers(raw: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut inside_backtick = false;
    let mut current = String::new();
    for ch in raw.chars() {
        if ch == '`' {
            if inside_backtick {
                let cleaned = current.trim().to_ascii_lowercase();
                if cleaned.len() >= 3 && !cleaned.contains(' ') && !is_issue_ref_like(&cleaned) {
                    out.insert(cleaned);
                }
                current.clear();
            }
            inside_backtick = !inside_backtick;
        } else if inside_backtick {
            current.push(ch);
        }
    }
    for piece in raw.split_whitespace() {
        let trimmed = trim_word_punctuation(piece).to_ascii_lowercase();
        if trimmed.len() >= 4
            && !is_issue_ref_like(&trimmed)
            && ((trimmed.contains('-') && trimmed.chars().any(|c| c.is_ascii_digit()))
                || (trimmed.contains('/') && trimmed.chars().any(|c| c.is_ascii_digit()))
                || (trimmed.contains('.') && trimmed.contains('_')))
        {
            out.insert(trimmed);
        }
    }
    out
}

fn is_issue_ref_like(token: &str) -> bool {
    token.contains('#')
}

fn split_raw_words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for ch in text.chars() {
        if ch.is_whitespace() {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
        } else if matches!(ch, ';' | ',') {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            out.push(ch.to_string());
        } else {
            current.push(ch);
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

fn is_clause_boundary(token: &str) -> bool {
    matches!(token, ";" | ",")
}

fn trim_word_punctuation(word: &str) -> &str {
    word.trim_matches(|ch: char| {
        !ch.is_alphanumeric() && ch != '-' && ch != '_' && ch != '/' && ch != '#'
    })
}

fn is_pure_negator(lower: &str) -> bool {
    matches!(
        lower,
        "not"
            | "no"
            | "never"
            | "without"
            | "neither"
            | "nor"
            | "cannot"
            | "cant"
            | "dont"
            | "doesnt"
            | "wont"
            | "mustnt"
    )
}

fn is_restrictive_verb(lower: &str) -> bool {
    matches!(
        lower,
        "disable"
            | "disables"
            | "disabled"
            | "disabling"
            | "remove"
            | "removes"
            | "removed"
            | "removing"
            | "delete"
            | "deletes"
            | "deleted"
            | "deleting"
            | "drop"
            | "drops"
            | "dropped"
            | "dropping"
            | "forbid"
            | "forbids"
            | "forbidden"
            | "forbidding"
            | "disallow"
            | "disallows"
            | "disallowed"
            | "deprecate"
            | "deprecates"
            | "deprecated"
    )
}

fn classify_verb_stage(lower: &str) -> Option<VerbStage> {
    if matches!(
        lower,
        "test"
            | "tests"
            | "testing"
            | "tested"
            | "exercise"
            | "exercises"
            | "exercising"
            | "benchmark"
            | "benchmarks"
            | "benchmarking"
            | "fuzz"
            | "fuzzes"
            | "fuzzing"
            | "certify"
            | "certifies"
            | "conformance"
    ) {
        return Some(VerbStage::Verify);
    }
    if matches!(
        lower,
        "embed"
            | "embeds"
            | "embedded"
            | "integrates"
            | "integrate"
            | "integrating"
            | "wire"
            | "wires"
            | "wiring"
            | "consume"
            | "consumes"
            | "consuming"
            | "mount"
            | "mounts"
            | "adopt"
            | "adopts"
            | "replay"
            | "replays"
    ) {
        return Some(VerbStage::Integrate);
    }
    if matches!(
        lower,
        "supply"
            | "supplies"
            | "supplied"
            | "supplying"
            | "provide"
            | "provides"
            | "provided"
            | "providing"
            | "implement"
            | "implements"
            | "implemented"
            | "implementing"
            | "build"
            | "builds"
            | "built"
            | "building"
            | "create"
            | "creates"
            | "created"
            | "creating"
            | "define"
            | "defines"
            | "defined"
            | "defining"
            | "establish"
            | "establishes"
            | "established"
            | "package"
            | "packages"
            | "packaging"
            | "validate"
            | "validates"
            | "verify"
            | "verifies"
            | "check"
            | "checks"
            | "enable"
            | "enables"
            | "format"
            | "formats"
    ) {
        return Some(VerbStage::Supply);
    }
    None
}

fn is_object_terminator(lower: &str) -> bool {
    matches!(
        lower,
        "in" | "into"
            | "inside"
            | "within"
            | "under"
            | "during"
            | "when"
            | "while"
            | "with"
            | "and"
            | "then"
            | "before"
            | "after"
            | "prior"
    )
}

fn is_coupling_word(lower: &str) -> bool {
    matches!(
        lower,
        "agree"
            | "agrees"
            | "agreed"
            | "agreement"
            | "coordinate"
            | "coordinates"
            | "coordinated"
            | "coordinating"
            | "coupled"
            | "couples"
            | "coupling"
            | "shared"
            | "align"
            | "aligned"
            | "bidirectional"
            | "mutual"
    )
}

fn classify_delivery_target(lower: &str) -> Option<DeliveryTarget> {
    if matches!(lower, "demo" | "prototype" | "mock" | "spike" | "staging") {
        Some(DeliveryTarget::DemoOrPrototype)
    } else if matches!(lower, "client" | "distribution" | "production" | "customer") {
        Some(DeliveryTarget::ClientOrDistribution)
    } else {
        None
    }
}

/// Normalize a lowercase word into a deterministic stem, returning `None` for
/// stop words, bare numbers, and issue references.
#[must_use]
pub fn normalize_content_word(lower: &str) -> Option<String> {
    if lower.len() < 2 || lower.contains('#') || lower.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if is_stop_word(lower) {
        return None;
    }
    if let Some(canonical) = paraphrase_equivalence(lower) {
        return Some(canonical.to_owned());
    }
    if lower.contains('-') || lower.contains('_') || lower.contains('/') {
        return Some(lower.to_owned());
    }
    Some(morphological_stem(lower))
}

fn is_stop_word(lower: &str) -> bool {
    matches!(
        lower,
        "the"
            | "a"
            | "an"
            | "to"
            | "of"
            | "in"
            | "on"
            | "for"
            | "with"
            | "and"
            | "or"
            | "as"
            | "at"
            | "by"
            | "from"
            | "into"
            | "inside"
            | "that"
            | "this"
            | "these"
            | "those"
            | "it"
            | "its"
            | "is"
            | "are"
            | "was"
            | "were"
            | "be"
            | "been"
            | "being"
            | "will"
            | "can"
            | "may"
            | "should"
            | "must"
            | "would"
            | "could"
            | "when"
            | "while"
            | "where"
            | "which"
            | "who"
            | "any"
            | "all"
            | "each"
            | "every"
            | "one"
            | "two"
            | "new"
            | "existing"
            | "issue"
            | "issues"
            | "task"
            | "tasks"
            | "work"
            | "pull"
            | "request"
            | "requests"
            | "binary"
            | "taskalisk"
            | "none"
            | "true"
            | "false"
            | "only"
            | "also"
            | "still"
            | "once"
            | "after"
            | "until"
            | "during"
            | "under"
            | "over"
            | "against"
            | "through"
            | "across"
            | "within"
            | "belong"
            | "belongs"
            | "allow"
            | "allows"
            | "available"
            | "exist"
            | "exists"
    )
}

fn paraphrase_equivalence(lower: &str) -> Option<&'static str> {
    match lower {
        "validate" | "validates" | "validated" | "validating" | "validation" | "verify"
        | "verifies" | "verified" | "verifying" | "verification" | "check" | "checks"
        | "checked" | "checking" => Some("verif"),
        "refuse" | "refuses" | "refused" | "refusing" | "reject" | "rejects" | "rejected"
        | "rejecting" | "deny" | "denies" | "denied" => Some("refus"),
        "unpack" | "unpacks" | "unpacked" | "unpacking" | "extract" | "extracts" | "extracted"
        | "extracting" | "extraction" => Some("unpack"),
        "tamper" | "tampered" | "tampering" | "modify" | "modified" | "modifying" | "alter"
        | "altered" => Some("tamper"),
        "prior" | "before" => Some("befor"),
        "supply" | "supplies" | "supplied" | "supplying" | "provide" | "provides" | "provided"
        | "providing" => Some("suppli"),
        "embed" | "embeds" | "embedded" | "embedding" | "embeddings" => Some("embed"),
        "prerequisite" | "prerequisites" | "blocker" | "blockers" | "predecessor"
        | "predecessors" => Some("prerequisit"),
        "dependent" | "dependents" | "downstream" | "successor" | "successors" => {
            Some("downstream")
        }
        "duplicate" | "duplicates" | "duplicated" | "deduplicate" => Some("duplicat"),
        _ => None,
    }
}

fn morphological_stem(word: &str) -> String {
    for &(suffix, replacement, min_stem) in &[
        ("ations", "at", 3),
        ("ation", "at", 3),
        ("ition", "it", 3),
        ("ments", "", 4),
        ("ment", "", 4),
        ("ings", "", 4),
        ("ing", "", 4),
        ("ities", "it", 3),
        ("ity", "it", 3),
        ("ies", "i", 3),
        ("ers", "", 4),
        ("er", "", 4),
        ("ed", "", 4),
        ("es", "", 4),
        ("s", "", 3),
    ] {
        if let Some(prefix) = word.strip_suffix(suffix)
            && prefix.len() >= min_stem
        {
            let mut candidate = format!("{prefix}{replacement}");
            // Collapse doubled trailing consonant after stripping `-ing` / `-ed` (e.g. `running` -> `run`).
            let bytes = candidate.as_bytes();
            if bytes.len() >= 4
                && let (Some(&last), Some(&prev)) =
                    (bytes.last(), bytes.get(bytes.len().saturating_sub(2)))
                && last == prev
                && !matches!(last, b'l' | b's' | b'z')
            {
                candidate.pop();
            }
            return candidate;
        }
    }
    word.to_owned()
}
