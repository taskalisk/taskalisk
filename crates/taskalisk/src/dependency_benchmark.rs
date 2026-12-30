//! Time-bounded pre-start dependency benchmark, leakage detector, and scorer
//! (`taskalisk/taskalisk#665`).
//!
//! This module owns offline decoding, pre-cutoff leakage rejection, separate
//! capability-based adjudication scoring, and the declared-edge baseline for
//! historical Jim dependency misses (`flyingrobots/jim#439` and
//! `flyingrobots/jim#746`).

mod adjudication;
mod admission;
mod baseline;
mod corpus;
mod corpus_decode;
mod decode_error;
mod jim_capability_eval;
mod leakage;
mod scoring;
mod timestamp;

pub use adjudication::{
    ADJUDICATION_SCHEMA_VERSION, AdjudicationKey, CapabilityRequirement, CaseAdjudication,
    ExpectedDisposition, PostCutoffArtifact, PostCutoffArtifactKind, PostRepairDeclaredEdge,
    PreStartDetectability, TargetAdjudication,
};
pub use admission::{BenchmarkError, validate_corpus_pair};
pub use baseline::{
    CaseBaselineSummary, DeclaredEdgeBaselineReport, PostRepairVisibility,
    evaluate_declared_edge_baseline,
};
pub use corpus::{
    CaseObservation, EvaluationTarget, EvidenceOrigin, GapScoringImpact, HistoryStatus,
    IssueHistory, IssueRevisionSource, IssueSnapshot, IssueStateAtCutoff, MAX_CASES,
    MAX_CORPUS_BYTES, MAX_ITEMS_PER_CASE, OBSERVATIONS_SCHEMA_VERSION, ObservationCorpus,
    ObservationGap, SourceKind, SourceObservation,
};
pub use decode_error::CorpusDecodeError;
pub use jim_capability_eval::{
    AuditWorkCounters, JimPrestartAuditReport, JimPrestartComparisonReport,
    JimTargetQuestionOutcome, PreStartEvidenceClass, compare_jim_prestart_against_baseline,
    evaluate_jim_prestart_capabilities,
};
pub use leakage::{LeakageError, validate_no_leakage};
pub use scoring::{
    DependencyDirection, ItemEvaluation, ItemVerdict, Prediction, PredictionDecision, ScoreCard,
    ScoreCounters, score_predictions,
};
pub use timestamp::{TimestampParseError, UtcTimestamp};
