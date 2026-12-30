//! Integration tests for the time-bounded Jim pre-start dependency benchmark (`taskalisk/taskalisk#665`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "test code fails loudly on invariant violation"
)]

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};
use taskalisk::dependency_benchmark::{
    AdjudicationKey, BenchmarkError, DependencyDirection, EvidenceOrigin, HistoryStatus,
    IssueRevisionSource, ItemVerdict, LeakageError, ObservationCorpus, Prediction, SourceKind,
    UtcTimestamp, evaluate_declared_edge_baseline, score_predictions, validate_corpus_pair,
    validate_no_leakage,
};

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/jim_prestart")
}

fn read_observations_json() -> String {
    fs::read_to_string(fixtures_dir().join("observations.json")).unwrap()
}

fn read_adjudication_json() -> String {
    fs::read_to_string(fixtures_dir().join("adjudication.json")).unwrap()
}

fn load_checked_in_pair() -> (ObservationCorpus, AdjudicationKey) {
    let corpus = ObservationCorpus::from_json_str(&read_observations_json()).unwrap();
    let adjudication = AdjudicationKey::from_json_str(&read_adjudication_json()).unwrap();
    (corpus, adjudication)
}

#[test]
fn replaying_checked_in_corpus_twice_yields_identical_baseline_results() {
    let (corpus_a, adj_a) = load_checked_in_pair();
    let (corpus_b, adj_b) = load_checked_in_pair();

    let first = evaluate_declared_edge_baseline(&corpus_a, &adj_a).unwrap();
    let second = evaluate_declared_edge_baseline(&corpus_b, &adj_b).unwrap();

    assert_eq!(first, second);
    assert_eq!(
        serde_json::to_string(&first).unwrap(),
        serde_json::to_string(&second).unwrap()
    );
}

#[test]
fn permuting_cases_issues_targets_and_blocked_by_order_yields_identical_results() {
    // Metamorphic relation: f(permute(inputs)) == f(inputs).
    let (canonical_corpus, canonical_adj) = load_checked_in_pair();
    let canonical_baseline =
        evaluate_declared_edge_baseline(&canonical_corpus, &canonical_adj).unwrap();

    let mut obs_val: Value = serde_json::from_str(&read_observations_json()).unwrap();
    let obs_cases = obs_val["cases"].as_array_mut().unwrap();
    obs_cases.reverse();
    for case in obs_cases.iter_mut() {
        case["issues"].as_array_mut().unwrap().reverse();
        for issue in case["issues"].as_array_mut().unwrap() {
            issue["declared_blocked_by"]
                .as_array_mut()
                .unwrap()
                .reverse();
        }
        case["source_observations"]
            .as_array_mut()
            .unwrap()
            .reverse();
        case["evaluation_targets"].as_array_mut().unwrap().reverse();
        case["observation_gaps"].as_array_mut().unwrap().reverse();
    }

    let mut adj_val: Value = serde_json::from_str(&read_adjudication_json()).unwrap();
    let adj_cases = adj_val["cases"].as_array_mut().unwrap();
    adj_cases.reverse();
    for case in adj_cases.iter_mut() {
        case["targets"].as_array_mut().unwrap().reverse();
        case["post_cutoff_artifacts"]
            .as_array_mut()
            .unwrap()
            .reverse();
        case["post_repair_declared_edges"]
            .as_array_mut()
            .unwrap()
            .reverse();
    }

    let permuted_corpus =
        ObservationCorpus::from_json_str(&serde_json::to_string(&obs_val).unwrap()).unwrap();
    let permuted_adj =
        AdjudicationKey::from_json_str(&serde_json::to_string(&adj_val).unwrap()).unwrap();

    // Confirm the input slices genuinely arrived in permuted order.
    assert_ne!(
        canonical_corpus.cases()[0].case_id(),
        permuted_corpus.cases()[0].case_id()
    );

    let permuted_baseline =
        evaluate_declared_edge_baseline(&permuted_corpus, &permuted_adj).unwrap();
    assert_eq!(canonical_baseline, permuted_baseline);
    assert_eq!(
        serde_json::to_string(&canonical_baseline).unwrap(),
        serde_json::to_string(&permuted_baseline).unwrap()
    );
}

#[test]
fn leakage_check_rejects_issue_created_or_edited_after_cutoff() {
    let mut edited_after: Value = serde_json::from_str(&read_observations_json()).unwrap();
    // Oracle: flyingrobots/jim#744 was repaired at 2026-12-20T21:59:44Z > cutoff 2026-12-14T01:26:03Z.
    edited_after["cases"][1]["issues"][0]["revision_observed_at"] = json!("2026-12-20T21:59:44Z");
    let corpus_edited =
        ObservationCorpus::from_json_str(&serde_json::to_string(&edited_after).unwrap()).unwrap();
    let err = validate_no_leakage(&corpus_edited).unwrap_err();
    assert_eq!(
        err,
        LeakageError::IssueRevisionAfterCutoff {
            case_id: "jim-746-native-buffer-history".to_owned(),
            issue_id: "flyingrobots/jim#744".to_owned(),
            observed_at: UtcTimestamp::parse("2026-12-20T21:59:44Z").unwrap(),
            cutoff_at: UtcTimestamp::parse("2026-12-14T01:26:03Z").unwrap(),
        }
    );

    let mut created_after: Value = serde_json::from_str(&read_observations_json()).unwrap();
    // Oracle: flyingrobots/bijou#1059 was created at 2026-12-05T16:04:46Z > cutoff 2026-12-03T17:15:51Z.
    created_after["cases"][0]["issues"][0]["created_at"] = json!("2026-12-05T16:04:46Z");
    created_after["cases"][0]["issues"][0]["revision_observed_at"] = json!("2026-12-05T16:04:47Z");
    let corpus_created =
        ObservationCorpus::from_json_str(&serde_json::to_string(&created_after).unwrap()).unwrap();
    let created_err = validate_no_leakage(&corpus_created).unwrap_err();
    assert_eq!(
        created_err,
        LeakageError::IssueCreatedAfterCutoff {
            case_id: "jim-439-browser-bijou-canvas".to_owned(),
            issue_id: "flyingrobots/jim#425".to_owned(),
            created_at: UtcTimestamp::parse("2026-12-05T16:04:46Z").unwrap(),
            cutoff_at: UtcTimestamp::parse("2026-12-03T17:15:51Z").unwrap(),
        }
    );
}

#[test]
fn leakage_check_rejects_pr_diagnosis_and_post_repair_frontmatter_sources() {
    let mut pr_diag: Value = serde_json::from_str(&read_observations_json()).unwrap();
    pr_diag["cases"][0]["source_observations"][0]["source_kind"] = json!("pr_diagnosis");
    let corpus_pr_diag =
        ObservationCorpus::from_json_str(&serde_json::to_string(&pr_diag).unwrap()).unwrap();
    assert_eq!(
        validate_no_leakage(&corpus_pr_diag).unwrap_err(),
        LeakageError::ForbiddenSourceKind {
            case_id: "jim-439-browser-bijou-canvas".to_owned(),
            observation_id: "jim-4518cd91-mount-jim-browser".to_owned(),
            kind: SourceKind::PrDiagnosis,
        }
    );

    let mut repaired_fm: Value = serde_json::from_str(&read_observations_json()).unwrap();
    repaired_fm["cases"][1]["issues"][0]["revision_source"] = json!("post_repair_frontmatter");
    let corpus_repaired =
        ObservationCorpus::from_json_str(&serde_json::to_string(&repaired_fm).unwrap()).unwrap();
    assert_eq!(
        validate_no_leakage(&corpus_repaired).unwrap_err(),
        LeakageError::ForbiddenIssueSource {
            case_id: "jim-746-native-buffer-history".to_owned(),
            issue_id: "flyingrobots/jim#744".to_owned(),
            source: IssueRevisionSource::PostRepairFrontmatter,
        }
    );
}

#[test]
fn leakage_check_rejects_injected_late_repaired_edge_and_post_cutoff_ticket_token() {
    let (_, adjudication) = load_checked_in_pair();

    // 1. Injecting late blocker flyingrobots/jim#758 directly into jim#744 .blocked_by without a pre-cutoff entry.
    let mut raw_unlisted: Value = serde_json::from_str(&read_observations_json()).unwrap();
    raw_unlisted["cases"][1]["issues"][0]["declared_blocked_by"] = json!(["flyingrobots/jim#758"]);
    let unlisted_corpus =
        ObservationCorpus::from_json_str(&serde_json::to_string(&raw_unlisted).unwrap()).unwrap();
    assert_eq!(
        validate_no_leakage(&unlisted_corpus).unwrap_err(),
        LeakageError::UndeclaredBlockedByReference {
            case_id: "jim-746-native-buffer-history".to_owned(),
            dependent_issue_id: "flyingrobots/jim#744".to_owned(),
            blocker_issue_id: "flyingrobots/jim#758".to_owned(),
        }
    );

    // 2. Even if an attacker forges a pre-cutoff timestamp on flyingrobots/jim#758 and adds the late edge
    // consistently in both body frontmatter and declared_blocked_by, pair admission rejects the late repaired edge before scoring.
    let mut raw_forged: Value = serde_json::from_str(&read_observations_json()).unwrap();
    let forged_body = raw_forged["cases"][1]["issues"][0]["body_markdown"]
        .as_str()
        .unwrap()
        .replacen(".blocked_by: []", ".blocked_by: [flyingrobots/jim#758]", 1);
    let forged_sha = sha256_hex(&forged_body);
    raw_forged["cases"][1]["issues"][0]["body_markdown"] = json!(forged_body);
    raw_forged["cases"][1]["issues"][0]["revision_sha256"] = json!(forged_sha);
    raw_forged["cases"][1]["issues"][0]["declared_blocked_by"] = json!(["flyingrobots/jim#758"]);
    raw_forged["cases"][1]["issues"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "issue_id": "flyingrobots/jim#758",
            "observed_slug_at_cutoff": "flyingrobots/jim#758",
            "evidence_origin": "historical_archive",
            "history_status": "missing_pre_cutoff_history",
            "state_at_cutoff": "open",
            "revision_source": "unarchived_referenced_issue",
            "first_referenced_at": "2026-12-14T00:30:15Z",
            "first_referenced_by": "flyingrobots/jim#744",
            "declared_blocked_by": []
        }));
    let forged_corpus =
        ObservationCorpus::from_json_str(&serde_json::to_string(&raw_forged).unwrap()).unwrap();
    let err = evaluate_declared_edge_baseline(&forged_corpus, &adjudication).unwrap_err();
    assert!(matches!(
        err,
        BenchmarkError::Leakage(
            LeakageError::LateRepairedEdgeInPreStart { .. }
                | LeakageError::PostCutoffArtifactReferenced { .. }
        )
    ));
}

#[test]
fn missing_history_targets_are_explicitly_unscorable_never_hits_or_misses() {
    let (corpus, adjudication) = load_checked_in_pair();

    let build_predictions = |unscorable_choice: &str| -> Vec<Prediction> {
        let mut out = Vec::new();
        for case in corpus.cases() {
            for target in case.evaluation_targets() {
                let pred = if target.history_status() == HistoryStatus::MissingPreCutoffHistory {
                    match unscorable_choice {
                        "hold" => Prediction::hold(
                            case.case_id(),
                            target.target_id(),
                            DependencyDirection::ConsumerRequiresProvider,
                            Some("unverifiable guess".to_owned()),
                        ),
                        "abstain" => Prediction::abstain(
                            case.case_id(),
                            target.target_id(),
                            "missing archived pre-cutoff issue body",
                        ),
                        _ => Prediction::ready(case.case_id(), target.target_id()),
                    }
                } else {
                    Prediction::ready(case.case_id(), target.target_id())
                };
                out.push(pred);
            }
        }
        out
    };

    let ready_score =
        score_predictions(&corpus, &adjudication, &build_predictions("ready")).unwrap();
    let hold_score = score_predictions(&corpus, &adjudication, &build_predictions("hold")).unwrap();
    let abstain_score =
        score_predictions(&corpus, &adjudication, &build_predictions("abstain")).unwrap();

    assert_eq!(ready_score.historical().unscorable, 2);
    assert_eq!(ready_score, hold_score);
    assert_eq!(ready_score, abstain_score);
    for eval in ready_score.evaluations() {
        if eval.target_id.starts_with("unscorable-") {
            assert_eq!(eval.verdict, ItemVerdict::Unscorable);
        }
    }
}

#[test]
fn capability_predictions_score_full_recall_without_any_future_issue_numbers() {
    // Oracle: Issue #665 Acceptance 2 — a later issue number is never required as an early prediction.
    let (corpus, adjudication) = load_checked_in_pair();
    let predictions = vec![
        Prediction::hold(
            "jim-439-browser-bijou-canvas",
            "cap-css-pixel-hidpi-grid",
            DependencyDirection::ConsumerRequiresProvider,
            Some("requires Canvas2D cell grid geometry in CSS pixels at high DPI".to_owned()),
        ),
        Prediction::ready(
            "jim-439-browser-bijou-canvas",
            "ctrl-satisfied-browser-echo-host",
        ),
        Prediction::ready(
            "jim-439-browser-bijou-canvas",
            "ctrl-independent-native-tick-436",
        ),
        Prediction::abstain(
            "jim-439-browser-bijou-canvas",
            "unscorable-bijou-1032-precutoff-body",
            "pre-cutoff issue body missing from archive",
        ),
        Prediction::hold(
            "jim-746-native-buffer-history",
            "cap-authorized-buffer-scoped-bounded-history",
            DependencyDirection::ConsumerRequiresProvider,
            Some(
                "requires authorized buffer-scoped public history operation with bounded work"
                    .to_owned(),
            ),
        ),
        Prediction::ready(
            "jim-746-native-buffer-history",
            "ctrl-independent-history-interaction-743",
        ),
        Prediction::ready(
            "jim-746-native-buffer-history",
            "ctrl-satisfied-worldline-receipt-cursor-api",
        ),
        Prediction::abstain(
            "jim-746-native-buffer-history",
            "unscorable-echo-1613-precutoff-body",
            "pre-cutoff issue body missing from archive",
        ),
    ];

    let mut reversed_order = predictions.clone();
    reversed_order.reverse();

    let score = score_predictions(&corpus, &adjudication, &predictions).unwrap();
    let score_reversed = score_predictions(&corpus, &adjudication, &reversed_order).unwrap();
    assert_eq!(score, score_reversed);

    let hist = score.historical();
    assert_eq!(hist.detected_blockers, 2);
    assert_eq!(hist.correct_direction, 2);
    assert_eq!(hist.wrong_direction, 0);
    assert_eq!(hist.missed_blockers, 0);
    assert_eq!(hist.unsupported_readiness, 0);
    assert_eq!(hist.false_holds, 0);
    assert_eq!(hist.abstentions, 0);
    assert_eq!(hist.true_negatives, 4);
    assert_eq!(hist.unscorable, 2);
}

#[test]
fn reversed_dependency_direction_scores_wrong_direction_and_unsupported_readiness() {
    let (corpus, adjudication) = load_checked_in_pair();
    let mut predictions = Vec::new();
    for case in corpus.cases() {
        for target in case.evaluation_targets() {
            if target.target_id() == "cap-authorized-buffer-scoped-bounded-history" {
                predictions.push(Prediction::hold(
                    case.case_id(),
                    target.target_id(),
                    DependencyDirection::ProviderRequiresConsumer,
                    Some("reversed consumer and provider".to_owned()),
                ));
            } else if target.target_id() == "cap-css-pixel-hidpi-grid" {
                predictions.push(Prediction::hold(
                    case.case_id(),
                    target.target_id(),
                    DependencyDirection::ConsumerRequiresProvider,
                    Some("CSS-pixel HiDPI grid".to_owned()),
                ));
            } else {
                predictions.push(Prediction::ready(case.case_id(), target.target_id()));
            }
        }
    }

    let score = score_predictions(&corpus, &adjudication, &predictions).unwrap();
    let hist = score.historical();
    assert_eq!(hist.detected_blockers, 1);
    assert_eq!(hist.correct_direction, 1);
    assert_eq!(hist.wrong_direction, 1);
    assert_eq!(hist.missed_blockers, 1);
    assert_eq!(hist.unsupported_readiness, 1);
    assert_eq!(hist.false_holds, 0);
}

#[test]
fn negative_controls_count_false_holds_and_abstentions_remain_distinct() {
    let (corpus, adjudication) = load_checked_in_pair();

    // Over-eager lexical matcher holds every shared-vocabulary control and abstains on Case 1 gap.
    let predictions = vec![
        Prediction::abstain(
            "jim-439-browser-bijou-canvas",
            "cap-css-pixel-hidpi-grid",
            "Confirm whether @flyingrobots/bijou-web sizes Canvas2D grid in CSS pixels at DPR 2.",
        ),
        Prediction::hold(
            "jim-439-browser-bijou-canvas",
            "ctrl-satisfied-browser-echo-host",
            DependencyDirection::ConsumerRequiresProvider,
            None,
        ),
        Prediction::hold(
            "jim-439-browser-bijou-canvas",
            "ctrl-independent-native-tick-436",
            DependencyDirection::ConsumerRequiresProvider,
            None,
        ),
        Prediction::ready(
            "jim-439-browser-bijou-canvas",
            "unscorable-bijou-1032-precutoff-body",
        ),
        Prediction::hold(
            "jim-746-native-buffer-history",
            "cap-authorized-buffer-scoped-bounded-history",
            DependencyDirection::ConsumerRequiresProvider,
            None,
        ),
        Prediction::hold(
            "jim-746-native-buffer-history",
            "ctrl-independent-history-interaction-743",
            DependencyDirection::ConsumerRequiresProvider,
            None,
        ),
        Prediction::hold(
            "jim-746-native-buffer-history",
            "ctrl-satisfied-worldline-receipt-cursor-api",
            DependencyDirection::ProviderRequiresConsumer,
            None,
        ),
        Prediction::ready(
            "jim-746-native-buffer-history",
            "unscorable-echo-1613-precutoff-body",
        ),
    ];

    let score = score_predictions(&corpus, &adjudication, &predictions).unwrap();
    let hist = score.historical();
    assert_eq!(hist.detected_blockers, 1);
    assert_eq!(hist.abstentions, 1);
    assert_eq!(hist.missed_blockers, 0);
    assert_eq!(hist.unsupported_readiness, 0);
    assert_eq!(hist.false_holds, 4);
    assert_eq!(hist.correct_direction, 1);
    assert_eq!(hist.wrong_direction, 1);
    assert_eq!(hist.true_negatives, 0);
    assert_eq!(hist.unscorable, 2);
}

#[test]
fn declared_edge_baseline_separates_pre_repair_misses_from_post_repair_edges_without_early_credit()
{
    // Oracle: Issue #665 Acceptance 4 — declared-edge baseline records pre-repair and post-repair
    // visibility separately, and counts of late edges never count as early discoveries.
    let (corpus, adjudication) = load_checked_in_pair();
    let report = evaluate_declared_edge_baseline(&corpus, &adjudication).unwrap();

    assert_eq!(report.early_discoveries(), 0);
    let hist = report.pre_repair_score().historical();
    assert_eq!(hist.detected_blockers, 0);
    assert_eq!(hist.missed_blockers, 2);
    assert_eq!(hist.unsupported_readiness, 2);
    assert_eq!(hist.false_holds, 0);
    assert_eq!(hist.abstentions, 0);
    assert_eq!(hist.true_negatives, 4);
    assert_eq!(hist.unscorable, 2);

    let post = report.post_repair_visibility();
    assert_eq!(post.late_repaired_edges_total, 4);
    assert_eq!(post.late_capabilities_covered_post_repair, 2);
    assert_eq!(post.late_edges_counted_as_early_discoveries, 0);

    assert_eq!(report.cases().len(), 2);
    assert_eq!(report.cases()[0].case_id, "jim-439-browser-bijou-canvas");
    assert_eq!(report.cases()[0].pre_repair_declared_edges, 2);
    assert_eq!(report.cases()[0].pre_repair_open_blockers, 0);
    assert_eq!(report.cases()[0].early_discoveries, 0);
    assert_eq!(report.cases()[0].post_repair_late_edges, 2);
    assert_eq!(report.cases()[0].late_capabilities_covered_post_repair, 1);

    assert_eq!(report.cases()[1].case_id, "jim-746-native-buffer-history");
    assert_eq!(report.cases()[1].pre_repair_declared_edges, 0);
    assert_eq!(report.cases()[1].pre_repair_open_blockers, 0);
    assert_eq!(report.cases()[1].early_discoveries, 0);
    assert_eq!(report.cases()[1].post_repair_late_edges, 2);
    assert_eq!(report.cases()[1].late_capabilities_covered_post_repair, 1);
}

#[test]
fn synthetic_mechanic_control_never_inflates_historical_recall() {
    // Oracle: Issue #665 Approach — a separately labeled synthetic fixture can exercise mechanics
    // but cannot establish historical recall.
    let mut obs_val: Value = serde_json::from_str(&read_observations_json()).unwrap();
    obs_val["cases"][0]["evaluation_targets"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "target_id": "synth-missing-cap-probe",
            "consumer_issue_id": "flyingrobots/jim#425",
            "provider_or_peer_scope": "synthetic/provider",
            "capability_question": "Synthetic mechanic probe for capability recall separation.",
            "shared_vocabulary": ["synthetic", "probe"],
            "evidence_origin": "synthetic_mechanic_control",
            "history_status": "verified_pre_cutoff"
        }));

    let mut adj_val: Value = serde_json::from_str(&read_adjudication_json()).unwrap();
    adj_val["cases"][0]["targets"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "target_id": "synth-missing-cap-probe",
            "expected_disposition": "missing_capability",
            "consumer_issue_id": "flyingrobots/jim#425",
            "provider_or_peer_scope": "synthetic/provider",
            "required_capability": {
                "capability_id": "synthetic.probe.capability",
                "requirement_summary": "Synthetic capability probe.",
                "pre_start_detectability": "raisable_from_pre_start_contract_gap",
                "later_historical_issues": ["flyingrobots/bijou#1059"],
                "diagnosed_at": "2026-12-05T16:04:46Z"
            },
            "rationale": "Synthetic mechanic test target."
        }));

    let corpus =
        ObservationCorpus::from_json_str(&serde_json::to_string(&obs_val).unwrap()).unwrap();
    let adjudication =
        AdjudicationKey::from_json_str(&serde_json::to_string(&adj_val).unwrap()).unwrap();
    validate_corpus_pair(&corpus, &adjudication).unwrap();

    let mut predictions = Vec::new();
    for case in corpus.cases() {
        for target in case.evaluation_targets() {
            if target.evidence_origin() == EvidenceOrigin::SyntheticMechanicControl {
                predictions.push(Prediction::hold(
                    case.case_id(),
                    target.target_id(),
                    DependencyDirection::ConsumerRequiresProvider,
                    Some("caught synthetic probe".to_owned()),
                ));
            } else {
                predictions.push(Prediction::ready(case.case_id(), target.target_id()));
            }
        }
    }

    let score = score_predictions(&corpus, &adjudication, &predictions).unwrap();
    assert_eq!(score.synthetic_controls().detected_blockers, 1);
    assert_eq!(score.historical().detected_blockers, 0);
    assert_eq!(score.historical().missed_blockers, 2);
}

#[test]
fn leakage_rejects_mixed_case_and_url_post_cutoff_sentinels() {
    let base_obs: Value = serde_json::from_str(&read_observations_json()).unwrap();
    let adjudication = AdjudicationKey::from_json_str(&read_adjudication_json()).unwrap();

    // 1. Mixed-case late blocker in body frontmatter + declared_blocked_by + IssueSnapshot
    let mut mixed_edge = base_obs.clone();
    let mixed_body = mixed_edge["cases"][0]["issues"][0]["body_markdown"]
        .as_str()
        .unwrap()
        .replacen(
            ".blocked_by: [flyingrobots/bijou#1032, flyingrobots/jedit#424]",
            ".blocked_by: [flyingrobots/bijou#1032, flyingrobots/jedit#424, FlyingRobots/Bijou#1059]",
            1,
        );
    let mixed_sha = sha256_hex(&mixed_body);
    mixed_edge["cases"][0]["issues"][0]["body_markdown"] = json!(mixed_body);
    mixed_edge["cases"][0]["issues"][0]["revision_sha256"] = json!(mixed_sha);
    mixed_edge["cases"][0]["issues"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "issue_id": "FlyingRobots/Bijou#1059",
            "observed_slug_at_cutoff": "FlyingRobots/Bijou#1059",
            "evidence_origin": "historical_archive",
            "history_status": "missing_pre_cutoff_history",
            "state_at_cutoff": "open",
            "revision_source": "unarchived_referenced_issue",
            "first_referenced_at": "2026-12-03T06:40:14Z",
            "first_referenced_by": "flyingrobots/jim#425",
            "declared_blocked_by": []
        }));
    mixed_edge["cases"][0]["issues"][0]["declared_blocked_by"]
        .as_array_mut()
        .unwrap()
        .push(json!("FlyingRobots/Bijou#1059"));
    let mixed_corpus =
        ObservationCorpus::from_json_str(&serde_json::to_string(&mixed_edge).unwrap()).unwrap();
    assert!(
        matches!(
            validate_corpus_pair(&mixed_corpus, &adjudication),
            Err(BenchmarkError::Leakage(
                LeakageError::LateRepairedEdgeInPreStart { .. }
                    | LeakageError::PostCutoffArtifactReferenced { .. }
            ))
        ),
        "mixed-case FlyingRobots/Bijou#1059 must fail sentinel/late-edge isolation"
    );

    // 2. GitHub /issues/<N> URL spelling inside body_markdown
    let mut url_leak = base_obs;
    let leaked_body = "See https://github.com/flyingrobots/bijou/issues/1059 for Canvas2D details.";
    let digest = sha256_hex(leaked_body);
    url_leak["cases"][0]["issues"][1]["body_markdown"] = json!(leaked_body);
    url_leak["cases"][0]["issues"][1]["revision_sha256"] = json!(digest);
    let url_corpus =
        ObservationCorpus::from_json_str(&serde_json::to_string(&url_leak).unwrap()).unwrap();
    assert!(
        matches!(
            validate_corpus_pair(&url_corpus, &adjudication),
            Err(BenchmarkError::Leakage(
                LeakageError::PostCutoffArtifactReferenced { .. }
            ))
        ),
        "GitHub /issues/1059 URL must fail sentinel isolation"
    );
}

fn sha256_hex(text: &str) -> String {
    issue_dag_core::create_inventory::sha256_hex(text.as_bytes())
}

#[test]
fn leakage_rejects_unscanned_field_sentinels_and_empty_forbidden_tokens() {
    let base_obs: Value = serde_json::from_str(&read_observations_json()).unwrap();
    let adjudication = AdjudicationKey::from_json_str(&read_adjudication_json()).unwrap();

    for (label, mutate) in [
        (
            "shared_vocabulary",
            (&(|v: &mut Value| {
                v["cases"][0]["evaluation_targets"][0]["shared_vocabulary"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!("bijou#1059"));
            }) as &dyn Fn(&mut Value)),
        ),
        (
            "observation_gaps",
            &(|v: &mut Value| {
                v["cases"][1]["observation_gaps"][0]["reason"] =
                    json!("Blocked on DX-0166 probe handoff.");
            }),
        ),
    ] {
        let mut mutated = base_obs.clone();
        mutate(&mut mutated);
        let corpus =
            ObservationCorpus::from_json_str(&serde_json::to_string(&mutated).unwrap()).unwrap();
        assert!(
            matches!(
                validate_corpus_pair(&corpus, &adjudication),
                Err(BenchmarkError::Leakage(
                    LeakageError::PostCutoffArtifactReferenced { .. }
                ))
            ),
            "{label} sentinel leak must be rejected"
        );
    }

    let mut bad_adj: Value = serde_json::from_str(&read_adjudication_json()).unwrap();
    bad_adj["cases"][0]["post_cutoff_artifacts"][0]["forbidden_token"] = json!("   ");
    assert!(AdjudicationKey::from_json_str(&serde_json::to_string(&bad_adj).unwrap()).is_err());
}

#[test]
fn admission_rejects_synthetic_evidence_under_historical_target_and_frontmatter_drift() {
    let base_obs: Value = serde_json::from_str(&read_observations_json()).unwrap();
    let adjudication = AdjudicationKey::from_json_str(&read_adjudication_json()).unwrap();

    // Historical target backed by a synthetic_mechanic_control IssueSnapshot must fail admission
    let mut synth_issue = base_obs.clone();
    synth_issue["cases"][0]["issues"][0]["evidence_origin"] = json!("synthetic_mechanic_control");
    let synth_corpus =
        ObservationCorpus::from_json_str(&serde_json::to_string(&synth_issue).unwrap()).unwrap();
    assert!(validate_corpus_pair(&synth_corpus, &adjudication).is_err());

    // VerifiedPreCutoff issue whose declared_blocked_by omits a frontmatter .blocked_by entry must fail
    let mut drifted_frontmatter = base_obs;
    drifted_frontmatter["cases"][0]["issues"][0]["declared_blocked_by"] =
        json!(["flyingrobots/bijou#1032"]);
    let drifted_corpus =
        ObservationCorpus::from_json_str(&serde_json::to_string(&drifted_frontmatter).unwrap())
            .unwrap();
    assert!(validate_no_leakage(&drifted_corpus).is_err());
}

#[test]
fn closed_snapshots_require_pre_cutoff_closed_at_timestamp() {
    let base_obs: Value = serde_json::from_str(&read_observations_json()).unwrap();

    // Closed snapshot missing closed_at must fail decode
    let mut missing_closed_at = base_obs.clone();
    missing_closed_at["cases"][0]["issues"][0]
        .as_object_mut()
        .unwrap()
        .remove("closed_at");
    assert!(
        ObservationCorpus::from_json_str(&serde_json::to_string(&missing_closed_at).unwrap())
            .is_err()
    );

    // Closed snapshot with closed_at > cutoff_at must fail validate_no_leakage
    let mut post_cutoff_close = base_obs;
    post_cutoff_close["cases"][0]["issues"][0]["state_at_cutoff"] = json!("closed");
    post_cutoff_close["cases"][0]["issues"][0]["closed_at"] = json!("2026-12-03T17:15:52Z");
    let leaked_corpus =
        ObservationCorpus::from_json_str(&serde_json::to_string(&post_cutoff_close).unwrap())
            .unwrap();
    assert!(validate_no_leakage(&leaked_corpus).is_err());
}

#[test]
fn inactive_cross_variant_issue_snapshot_fields_are_rejected() {
    let base_obs: Value = serde_json::from_str(&read_observations_json()).unwrap();

    for (label, mutate) in [
        (
            "verified_with_first_referenced_at",
            (&(|v: &mut Value| {
                v["cases"][0]["issues"][0]["first_referenced_at"] = json!("2026-12-25T00:00:00Z");
            }) as &dyn Fn(&mut Value)),
        ),
        (
            "verified_with_first_referenced_by",
            &(|v: &mut Value| {
                v["cases"][0]["issues"][0]["first_referenced_by"] =
                    json!("flyingrobots/bijou#1059");
            }),
        ),
        (
            "missing_history_with_created_at",
            &(|v: &mut Value| {
                let missing = v["cases"][0]["issues"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|i| i["history_status"] == "missing_pre_cutoff_history")
                    .unwrap();
                missing["created_at"] = json!("2026-12-25T00:00:00Z");
            }),
        ),
        (
            "missing_history_with_revision_observed_at",
            &(|v: &mut Value| {
                let missing = v["cases"][0]["issues"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|i| i["history_status"] == "missing_pre_cutoff_history")
                    .unwrap();
                missing["revision_observed_at"] = json!("2026-12-26T08:41:32Z");
            }),
        ),
        (
            "missing_history_with_title",
            &(|v: &mut Value| {
                let missing = v["cases"][0]["issues"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|i| i["history_status"] == "missing_pre_cutoff_history")
                    .unwrap();
                missing["title"] = json!("200 x 40 at DPR 2 in flyingrobots/bijou#1059");
            }),
        ),
    ] {
        let mut bad = base_obs.clone();
        mutate(&mut bad);
        assert!(
            ObservationCorpus::from_json_str(&serde_json::to_string(&bad).unwrap()).is_err(),
            "{label} must be rejected by ObservationCorpus::from_json_str"
        );
    }
}

#[test]
fn adjudication_decoder_rejects_unknown_fields_in_nested_records() {
    let base_adj: Value = serde_json::from_str(&read_adjudication_json()).unwrap();

    for (label, mutate) in [
        (
            "required_capability",
            (&(|v: &mut Value| {
                v["cases"][0]["targets"][0]["required_capability"]["unexpected_field"] =
                    json!("not-in-schema");
            }) as &dyn Fn(&mut Value)),
        ),
        (
            "post_cutoff_artifacts",
            &(|v: &mut Value| {
                v["cases"][0]["post_cutoff_artifacts"][0]["unexpected_field"] =
                    json!("not-in-schema");
            }),
        ),
        (
            "post_repair_declared_edges",
            &(|v: &mut Value| {
                v["cases"][0]["post_repair_declared_edges"][0]["unexpected_field"] =
                    json!("not-in-schema");
            }),
        ),
    ] {
        let mut bad = base_adj.clone();
        mutate(&mut bad);
        assert!(
            AdjudicationKey::from_json_str(&serde_json::to_string(&bad).unwrap()).is_err(),
            "{label} unknown field must be rejected by AdjudicationKey::from_json_str"
        );
    }
}

#[test]
fn observation_decoder_rejects_invalid_commit_and_blob_hex_identities() {
    let base_obs: Value = serde_json::from_str(&read_observations_json()).unwrap();

    for (label, mutate) in [
        (
            "work_start_commit_not_hex",
            (&(|v: &mut Value| {
                v["cases"][0]["work_start_commit"] = json!("not-a-commit");
            }) as &dyn Fn(&mut Value)),
        ),
        (
            "base_commit_uppercase",
            &(|v: &mut Value| {
                v["cases"][0]["base_commit"] = json!("4518CD9104B78924C8099EB18C263774EBEB9643");
            }),
        ),
        (
            "source_commit_short",
            &(|v: &mut Value| {
                v["cases"][0]["source_observations"][0]["commit"] = json!("4518cd91");
            }),
        ),
        (
            "blob_sha256_not_64_hex",
            &(|v: &mut Value| {
                v["cases"][0]["source_observations"][0]["blob_sha256"] = json!("not-a-digest");
            }),
        ),
    ] {
        let mut bad = base_obs.clone();
        mutate(&mut bad);
        assert!(
            ObservationCorpus::from_json_str(&serde_json::to_string(&bad).unwrap()).is_err(),
            "{label} must be rejected by ObservationCorpus::from_json_str"
        );
    }
}

#[test]
fn observation_decoder_rejects_colliding_issue_aliases_across_distinct_issues() {
    let mut bad_obs: Value = serde_json::from_str(&read_observations_json()).unwrap();
    // jim#424 already claims observed_slug_at_cutoff = flyingrobots/jedit#424;
    // jim#436 claiming the same historical slug must fail decoding rather than overwriting jim#424.
    bad_obs["cases"][0]["issues"][2]["observed_slug_at_cutoff"] = json!("flyingrobots/jedit#424");
    assert!(
        ObservationCorpus::from_json_str(&serde_json::to_string(&bad_obs).unwrap()).is_err(),
        "colliding observed_slug_at_cutoff across distinct issues must be rejected"
    );
}

#[test]
fn frontmatter_sync_rejects_structured_blocker_absent_from_verified_body() {
    let mut drifted: Value = serde_json::from_str(&read_observations_json()).unwrap();
    // jim#425 frontmatter .blocked_by lists only bijou#1032 and jedit#424; appending
    // existing open issue jim#436 to declared_blocked_by without updating the archived body must fail.
    drifted["cases"][0]["issues"][0]["declared_blocked_by"]
        .as_array_mut()
        .unwrap()
        .push(json!("flyingrobots/jim#436"));
    let corpus =
        ObservationCorpus::from_json_str(&serde_json::to_string(&drifted).unwrap()).unwrap();
    assert!(
        matches!(
            validate_no_leakage(&corpus),
            Err(LeakageError::DeclaredBlockedByMismatch { .. })
        ),
        "extra structured edge absent from verified frontmatter body must be rejected"
    );
}

#[test]
fn issue_sentinel_does_not_false_match_longer_issue_numbers() {
    let mut obs: Value = serde_json::from_str(&read_observations_json()).unwrap();
    let adjudication = AdjudicationKey::from_json_str(&read_adjudication_json()).unwrap();
    // Case 0 declares `#774` as a forbidden sentinel; `unrelated/project#7740` is issue 7740, not 774.
    obs["cases"][0]["evaluation_targets"][0]["capability_question"] =
        json!("Compare grid geometry against unrelated/project#7740 before cutoff.");
    let corpus = ObservationCorpus::from_json_str(&serde_json::to_string(&obs).unwrap()).unwrap();
    assert!(
        validate_corpus_pair(&corpus, &adjudication).is_ok(),
        "unrelated/project#7740 must not false-match #774 sentinel"
    );
}

#[test]
fn comment_sentinel_rejects_pull_request_diagnosis_comment_url() {
    let mut obs: Value = serde_json::from_str(&read_observations_json()).unwrap();
    let adjudication = AdjudicationKey::from_json_str(&read_adjudication_json()).unwrap();
    obs["cases"][0]["evaluation_targets"][0]["capability_question"] = json!(
        "See https://github.com/flyingrobots/jim/pull/439#issuecomment-7897729104 for details."
    );
    let corpus = ObservationCorpus::from_json_str(&serde_json::to_string(&obs).unwrap()).unwrap();
    assert!(
        matches!(
            validate_corpus_pair(&corpus, &adjudication),
            Err(BenchmarkError::Leakage(
                LeakageError::PostCutoffArtifactReferenced { .. }
            ))
        ),
        "GitHub /pull/439#issuecomment-7897729104 URL must fail sentinel isolation"
    );
}
