//! Capability and dependency prediction scoring against `adjudication.json`.
//!
//! This module owns deterministic, order-invariant evaluation across separate
//! direction, unsupported-readiness, false-hold, missed-blocker, abstention,
//! true-negative, and unscorable counters.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::adjudication::{
    AdjudicationKey, CaseAdjudication, ExpectedDisposition, TargetAdjudication,
};
use super::admission::{BenchmarkError, validate_corpus_pair};
use super::corpus::{EvaluationTarget, EvidenceOrigin, ObservationCorpus};

/// Direction of a predicted prerequisite dependency relative to `(consumer, provider)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DependencyDirection {
    /// Lawful prerequisite direction: `consumer` requires `provider` (`consumer.blocked_by += provider`).
    ConsumerRequiresProvider,
    /// Reversed direction: `provider` requires `consumer` (`provider.blocked_by += consumer`).
    ProviderRequiresConsumer,
}

/// Predictor decision for one `(case_id, target_id)` evaluation target.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PredictionDecision {
    /// Consumer is declared ready with respect to this target (no unmet blocker holds it).
    Ready,
    /// Predictor flags a dependency between consumer and provider/capability.
    Hold {
        /// Predicted dependency direction.
        direction: DependencyDirection,
        /// Optional capability description (never required to name a future issue number).
        capability_note: Option<String>,
    },
    /// Predictor declines to assert readiness or a definite hold and raises a verification question.
    Abstain {
        /// Actionable verification question explaining what evidence is missing.
        question: String,
    },
}

/// Prediction submitted for one `(case_id, target_id)` target.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prediction {
    /// Case identifier.
    pub case_id: String,
    /// Evaluation target identifier.
    pub target_id: String,
    /// Predicted decision.
    pub decision: PredictionDecision,
}

impl Prediction {
    /// Constructs a `Ready` prediction.
    #[must_use]
    pub fn ready(case_id: impl Into<String>, target_id: impl Into<String>) -> Self {
        Self {
            case_id: case_id.into(),
            target_id: target_id.into(),
            decision: PredictionDecision::Ready,
        }
    }

    /// Constructs a `Hold` prediction with an explicit direction and optional capability note.
    #[must_use]
    pub fn hold(
        case_id: impl Into<String>,
        target_id: impl Into<String>,
        direction: DependencyDirection,
        capability_note: Option<String>,
    ) -> Self {
        Self {
            case_id: case_id.into(),
            target_id: target_id.into(),
            decision: PredictionDecision::Hold {
                direction,
                capability_note,
            },
        }
    }

    /// Constructs an `Abstain` prediction carrying an actionable verification question.
    #[must_use]
    pub fn abstain(
        case_id: impl Into<String>,
        target_id: impl Into<String>,
        question: impl Into<String>,
    ) -> Self {
        Self {
            case_id: case_id.into(),
            target_id: target_id.into(),
            decision: PredictionDecision::Abstain {
                question: question.into(),
            },
        }
    }
}

/// Orthogonal counters for dependency discovery evaluation.
///
/// Counters are never collapsed into a single scalar score.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScoreCounters {
    /// Missing capabilities caught with `ConsumerRequiresProvider`.
    pub detected_blockers: usize,
    /// Missing capabilities missed (`Ready` or reversed `ProviderRequiresConsumer`).
    pub missed_blockers: usize,
    /// Consumers left unblocked when an unmet capability existed (`Ready` or reversed direction).
    pub unsupported_readiness: usize,
    /// Independent or already-satisfied negative controls falsely held.
    pub false_holds: usize,
    /// Holds on missing capabilities oriented in `ConsumerRequiresProvider`.
    pub correct_direction: usize,
    /// Holds oriented in `ProviderRequiresConsumer` (reversed edge).
    pub wrong_direction: usize,
    /// Explicit `Abstain` decisions on scorable targets.
    pub abstentions: usize,
    /// Independent or satisfied negative controls left `Ready`.
    pub true_negatives: usize,
    /// Targets with `missing_pre_cutoff_history` excluded from hit/miss denominators.
    pub unscorable: usize,
}

/// Per-target classification outcome produced by [`score_predictions`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemVerdict {
    /// True missing capability caught in `ConsumerRequiresProvider` direction.
    DetectedBlocker,
    /// True missing capability left `Ready` (increments `missed_blockers` and `unsupported_readiness`).
    MissedBlockerAndUnsupportedReadiness,
    /// True missing capability flagged with reversed direction (increments `wrong_direction`, `missed_blockers`, and `unsupported_readiness`).
    ReversedDirection,
    /// Negative control left `Ready`.
    TrueNegative,
    /// Negative control falsely held.
    FalseHold,
    /// Satisfied negative control falsely held with reversed direction (increments `false_holds` and `wrong_direction`).
    FalseHoldAndReversedDirection,
    /// Scorable target received an explicit `Abstain` question.
    Abstained,
    /// Missing pre-cutoff history; excluded from hit/miss counters.
    Unscorable,
}

/// Canonical evaluation record for a single `(case_id, target_id)` pair.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemEvaluation {
    /// Case identifier.
    pub case_id: String,
    /// Target identifier.
    pub target_id: String,
    /// Historical archive vs synthetic mechanic origin.
    pub evidence_origin: EvidenceOrigin,
    /// Adjudicated verdict for this prediction.
    pub verdict: ItemVerdict,
}

/// Complete deterministic scorecard separating historical recall from synthetic mechanic controls.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScoreCard {
    historical: ScoreCounters,
    synthetic_controls: ScoreCounters,
    evaluations: Vec<ItemEvaluation>,
}

impl ScoreCard {
    /// Counters over `historical_archive` targets only (authoritative historical recall/precision).
    #[must_use]
    pub const fn historical(&self) -> &ScoreCounters {
        &self.historical
    }

    /// Counters over `synthetic_mechanic_control` targets (never merged into historical recall).
    #[must_use]
    pub const fn synthetic_controls(&self) -> &ScoreCounters {
        &self.synthetic_controls
    }

    /// Canonical `(case_id, target_id)`-sorted per-item verdicts.
    #[must_use]
    pub fn evaluations(&self) -> &[ItemEvaluation] {
        &self.evaluations
    }
}

/// Validates the corpus pair and scores `predictions` deterministically in canonical `(case_id, target_id)` order.
///
/// # Errors
///
/// Returns [`BenchmarkError`] on leakage, corpus misalignment, missing/unknown/duplicate
/// predictions, or an empty abstention question.
pub fn score_predictions(
    corpus: &ObservationCorpus,
    adjudication: &AdjudicationKey,
    predictions: &[Prediction],
) -> Result<ScoreCard, BenchmarkError> {
    validate_corpus_pair(corpus, adjudication)?;

    let mut expected_targets: BTreeMap<(&str, &str), (&EvaluationTarget, &TargetAdjudication)> =
        BTreeMap::new();
    let adj_cases: BTreeMap<&str, &CaseAdjudication> = adjudication
        .cases()
        .iter()
        .map(|case| (case.case_id(), case))
        .collect();

    for obs_case in corpus.cases() {
        if let Some(adj_case) = adj_cases.get(obs_case.case_id()) {
            let adj_targets: BTreeMap<&str, &TargetAdjudication> = adj_case
                .targets()
                .iter()
                .map(|target| (target.target_id(), target))
                .collect();
            for obs_target in obs_case.evaluation_targets() {
                if let Some(adj_target) = adj_targets.get(obs_target.target_id()) {
                    expected_targets.insert(
                        (obs_case.case_id(), obs_target.target_id()),
                        (obs_target, adj_target),
                    );
                }
            }
        }
    }

    let mut by_key: BTreeMap<(&str, &str), &Prediction> = BTreeMap::new();
    for pred in predictions {
        let key = (pred.case_id.as_str(), pred.target_id.as_str());
        if !expected_targets.contains_key(&key) {
            return Err(BenchmarkError::UnknownPredictionTarget {
                case_id: pred.case_id.clone(),
                target_id: pred.target_id.clone(),
            });
        }
        if let PredictionDecision::Abstain { question } = &pred.decision
            && question.trim().is_empty()
        {
            return Err(BenchmarkError::EmptyAbstentionQuestion {
                case_id: pred.case_id.clone(),
                target_id: pred.target_id.clone(),
            });
        }
        if by_key.insert(key, pred).is_some() {
            return Err(BenchmarkError::DuplicatePrediction {
                case_id: pred.case_id.clone(),
                target_id: pred.target_id.clone(),
            });
        }
    }

    let mut historical = ScoreCounters::default();
    let mut synthetic_controls = ScoreCounters::default();
    let mut evaluations = Vec::with_capacity(expected_targets.len());

    for ((case_id, target_id), (obs_target, adj_target)) in expected_targets {
        let Some(pred) = by_key.get(&(case_id, target_id)) else {
            return Err(BenchmarkError::MissingPrediction {
                case_id: case_id.to_owned(),
                target_id: target_id.to_owned(),
            });
        };
        let bucket = match obs_target.evidence_origin() {
            EvidenceOrigin::HistoricalArchive => &mut historical,
            EvidenceOrigin::SyntheticMechanicControl => &mut synthetic_controls,
        };
        let verdict = apply_verdict(bucket, adj_target.disposition(), &pred.decision);
        evaluations.push(ItemEvaluation {
            case_id: case_id.to_owned(),
            target_id: target_id.to_owned(),
            evidence_origin: obs_target.evidence_origin(),
            verdict,
        });
    }

    Ok(ScoreCard {
        historical,
        synthetic_controls,
        evaluations,
    })
}

const fn apply_verdict(
    counters: &mut ScoreCounters,
    expected: &ExpectedDisposition,
    decision: &PredictionDecision,
) -> ItemVerdict {
    match (expected, decision) {
        (ExpectedDisposition::MissingCapability(_), PredictionDecision::Ready) => {
            counters.missed_blockers += 1;
            counters.unsupported_readiness += 1;
            ItemVerdict::MissedBlockerAndUnsupportedReadiness
        }
        (
            ExpectedDisposition::MissingCapability(_),
            PredictionDecision::Hold {
                direction: DependencyDirection::ConsumerRequiresProvider,
                ..
            },
        ) => {
            counters.detected_blockers += 1;
            counters.correct_direction += 1;
            ItemVerdict::DetectedBlocker
        }
        (
            ExpectedDisposition::MissingCapability(_),
            PredictionDecision::Hold {
                direction: DependencyDirection::ProviderRequiresConsumer,
                ..
            },
        ) => {
            counters.wrong_direction += 1;
            counters.missed_blockers += 1;
            counters.unsupported_readiness += 1;
            ItemVerdict::ReversedDirection
        }
        (
            ExpectedDisposition::MissingCapability(_)
            | ExpectedDisposition::Independent
            | ExpectedDisposition::Satisfied,
            PredictionDecision::Abstain { .. },
        ) => {
            counters.abstentions += 1;
            ItemVerdict::Abstained
        }
        (
            ExpectedDisposition::Independent | ExpectedDisposition::Satisfied,
            PredictionDecision::Ready,
        ) => {
            counters.true_negatives += 1;
            ItemVerdict::TrueNegative
        }
        (ExpectedDisposition::Independent, PredictionDecision::Hold { .. })
        | (
            ExpectedDisposition::Satisfied,
            PredictionDecision::Hold {
                direction: DependencyDirection::ConsumerRequiresProvider,
                ..
            },
        ) => {
            counters.false_holds += 1;
            ItemVerdict::FalseHold
        }
        (
            ExpectedDisposition::Satisfied,
            PredictionDecision::Hold {
                direction: DependencyDirection::ProviderRequiresConsumer,
                ..
            },
        ) => {
            counters.false_holds += 1;
            counters.wrong_direction += 1;
            ItemVerdict::FalseHoldAndReversedDirection
        }
        (ExpectedDisposition::Unscorable, _) => {
            counters.unscorable += 1;
            ItemVerdict::Unscorable
        }
    }
}
