"""Validate the time-bounded Jim pre-start dependency corpus and answer key."""

from __future__ import annotations

import copy
import hashlib
import importlib
import json
import re
import unittest
from pathlib import Path

TESTS_DIR = Path(__file__).resolve().parent
FIXTURES_DIR = TESTS_DIR / "fixtures/jim_prestart"
VALIDATOR_PATH = TESTS_DIR / "vendor/parley/parley_emit.py"
OBSERVATIONS_PATH = FIXTURES_DIR / "observations.json"
ADJUDICATION_PATH = FIXTURES_DIR / "adjudication.json"
OBSERVATIONS_SCHEMA_PATH = FIXTURES_DIR / "observations.schema.json"
ADJUDICATION_SCHEMA_PATH = FIXTURES_DIR / "adjudication.schema.json"
README_PATH = FIXTURES_DIR / "README.md"

MAX_FIXTURE_BYTES = 1_048_576
UTC_TIMESTAMP_RE = re.compile(
    r"^(?P<year>[0-9]{4})-(?P<month>[0-9]{2})-(?P<day>[0-9]{2})T"
    r"(?P<hour>[0-9]{2}):(?P<minute>[0-9]{2}):(?P<second>[0-9]{2})Z\Z"
)
MACHINE_LOCAL_PATH_RE = re.compile(
    r"(?:/" + r"Users/|/" + r"home/|C:\\\\Users\\\\|/private/" + r"var/)"
)


def _reject_duplicate_keys(pairs: list[tuple[str, object]]) -> dict[str, object]:
    mapping: dict[str, object] = {}
    for key, value in pairs:
        if key in mapping:
            raise ValueError(f"duplicate JSON object key: {key!r}")
        mapping[key] = value
    return mapping


def _reject_nonfinite_constant(token: str) -> object:
    raise ValueError(f"non-finite JSON constant is forbidden: {token!r}")


def _load_strict_json(path: Path) -> dict[str, object]:
    raw_bytes = path.read_bytes()
    if len(raw_bytes) > MAX_FIXTURE_BYTES:
        raise ValueError(f"{path.name} exceeds {MAX_FIXTURE_BYTES} byte bound")
    decoded = json.loads(
        raw_bytes.decode("utf-8"),
        object_pairs_hook=_reject_duplicate_keys,
        parse_constant=_reject_nonfinite_constant,
    )
    if not isinstance(decoded, dict):
        raise ValueError(f"{path.name} root must be a JSON object")
    return decoded


def _pinned_validator() -> object:
    digest = hashlib.sha256(VALIDATOR_PATH.read_bytes()).hexdigest()
    pin = _load_strict_json(VALIDATOR_PATH.with_suffix(".pin.json"))
    if digest != pin.get("sha256"):
        raise RuntimeError("unpinned Parley validator")
    module = importlib.import_module("vendor.parley.parley_emit")
    if Path(str(getattr(module, "__file__", ""))).resolve() != VALIDATOR_PATH:
        raise RuntimeError("unexpected Parley validator import path")
    return module


def _parse_utc_tuple(value: str) -> tuple[int, int, int, int, int, int]:
    match = UTC_TIMESTAMP_RE.match(value)
    if match is None:
        raise ValueError(f"invalid UTC timestamp: {value!r}")
    year = int(match.group("year"))
    month = int(match.group("month"))
    day = int(match.group("day"))
    hour = int(match.group("hour"))
    minute = int(match.group("minute"))
    second = int(match.group("second"))
    if not (1 <= month <= 12):
        raise ValueError(f"month out of range in {value!r}")
    leap = (year % 4 == 0 and year % 100 != 0) or (year % 400 == 0)
    days_in_month = (
        31,
        29 if leap else 28,
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    )[month - 1]
    if not (1 <= day <= days_in_month):
        raise ValueError(f"day out of range in {value!r}")
    if not (0 <= hour <= 23 and 0 <= minute <= 59 and 0 <= second <= 59):
        raise ValueError(f"time out of range in {value!r}")
    return (year, month, day, hour, minute, second)


def _harvest_strings(node: object, pointer: str = "") -> list[tuple[str, str]]:
    found: list[tuple[str, str]] = []
    if isinstance(node, str):
        found.append((pointer or "/", node))
    elif isinstance(node, list):
        for idx, child in enumerate(node):
            found.extend(_harvest_strings(child, f"{pointer}/{idx}"))
    elif isinstance(node, dict):
        for key, child in node.items():
            escaped = key.replace("~", "~0").replace("/", "~1")
            found.extend(_harvest_strings(child, f"{pointer}/{escaped}"))
    return found


def _parse_issue_or_comment_ref(low: str) -> tuple[str, str, str | None] | None:
    if low.startswith("#") and len(low) > 1 and low[1:].isdigit():
        return ("", low[1:], None)
    if "#" in low:
        prefix, rest = low.split("#", 1)
        if prefix and not any(ch.isspace() for ch in prefix):
            if rest and rest.isdigit():
                return (prefix, rest, None)
            if "#" in rest:
                digits, fragment = rest.split("#", 1)
                if (
                    digits
                    and digits.isdigit()
                    and fragment
                    and not any(ch.isspace() for ch in fragment)
                ):
                    return (prefix, digits, fragment)
    return None


def _expand_sentinel_needles(low: str) -> list[tuple[str, bool]]:
    parsed = _parse_issue_or_comment_ref(low)
    if parsed is None:
        return [(low, False)]
    prefix, num, fragment = parsed
    needles: list[tuple[str, bool]] = [(low, True)]
    if prefix:
        suffix = f"#{fragment}" if fragment is not None else ""
        if fragment is not None:
            needles.append((f"#{num}{suffix}", True))
        for route in ("issues", "pull"):
            needles.append((f"{prefix}/{route}/{num}{suffix}", True))
            if "/" in prefix:
                _, repo_only = prefix.rsplit("/", 1)
                if repo_only:
                    needles.append((f"{repo_only}/{route}/{num}{suffix}", True))
    return needles


def _sentinel_needle_matches(low_text: str, pattern: str, require_boundary: bool) -> bool:
    if not require_boundary:
        return pattern in low_text
    start = 0
    while True:
        idx = low_text.find(pattern, start)
        if idx == -1:
            return False
        end = idx + len(pattern)
        if end >= len(low_text) or not (
            low_text[end].isascii()
            and (low_text[end].isalnum() or low_text[end] in ("_", "-"))
        ):
            return True
        start = idx + 1


class JimPrestartFixtureTests(unittest.TestCase):
    """Contract, provenance, and leakage checks for tests/fixtures/jim_prestart."""

    def setUp(self) -> None:
        self.validator = _pinned_validator()
        self.observations_schema = _load_strict_json(OBSERVATIONS_SCHEMA_PATH)
        self.adjudication_schema = _load_strict_json(ADJUDICATION_SCHEMA_PATH)
        self.observations = _load_strict_json(OBSERVATIONS_PATH)
        self.adjudication = _load_strict_json(ADJUDICATION_PATH)

    def test_observations_fixture_conforms_to_pinned_schema(self) -> None:
        check_record = getattr(self.validator, "check_record")
        result = check_record(self.observations, self.observations_schema)
        self.assertIsNone(result.unsupported)
        self.assertEqual(result.errors, [])
        self.assertTrue(result.ok)

    def test_adjudication_fixture_conforms_to_pinned_schema(self) -> None:
        check_record = getattr(self.validator, "check_record")
        result = check_record(self.adjudication, self.adjudication_schema)
        self.assertIsNone(result.unsupported)
        self.assertEqual(result.errors, [])
        self.assertTrue(result.ok)

    def test_observations_schema_rejects_unknown_fields_and_missing_body_on_verified_issue(
        self,
    ) -> None:
        check_record = getattr(self.validator, "check_record")
        with_extra = copy.deepcopy(self.observations)
        cases = with_extra["cases"]
        assert isinstance(cases, list)
        first_case = cases[0]
        assert isinstance(first_case, dict)
        first_case["unexpected_field"] = True
        extra_result = check_record(with_extra, self.observations_schema)
        self.assertFalse(extra_result.ok)

        missing_body = copy.deepcopy(self.observations)
        mb_cases = missing_body["cases"]
        assert isinstance(mb_cases, list)
        mb_first = mb_cases[0]
        assert isinstance(mb_first, dict)
        mb_issues = mb_first["issues"]
        assert isinstance(mb_issues, list)
        verified_issue = next(
            issue
            for issue in mb_issues
            if isinstance(issue, dict)
            and issue.get("history_status") == "verified_pre_cutoff"
        )
        del verified_issue["body_markdown"]
        mb_result = check_record(missing_body, self.observations_schema)
        self.assertFalse(mb_result.ok)

    def test_observations_schema_rejects_inactive_cross_variant_issue_fields(
        self,
    ) -> None:
        check_record = getattr(self.validator, "check_record")
        for field, value in (
            ("first_referenced_at", "2026-12-25T00:00:00Z"),
            ("first_referenced_by", "flyingrobots/bijou#1059"),
        ):
            payload = copy.deepcopy(self.observations)
            issues = payload["cases"][0]["issues"]
            assert isinstance(issues, list)
            verified_issue = next(
                i
                for i in issues
                if isinstance(i, dict)
                and i.get("history_status") == "verified_pre_cutoff"
            )
            verified_issue[field] = value
            res = check_record(payload, self.observations_schema)
            self.assertFalse(
                res.ok,
                f"verified_pre_cutoff carrying {field} must fail observations.schema.json",
            )

        for field, value in (
            ("created_at", "2026-12-25T00:00:00Z"),
            ("revision_observed_at", "2026-12-26T08:41:32Z"),
            ("title", "200 x 40 at DPR 2 in flyingrobots/bijou#1059"),
        ):
            payload = copy.deepcopy(self.observations)
            issues = payload["cases"][0]["issues"]
            assert isinstance(issues, list)
            missing_issue = next(
                i
                for i in issues
                if isinstance(i, dict)
                and i.get("history_status") == "missing_pre_cutoff_history"
            )
            missing_issue[field] = value
            res = check_record(payload, self.observations_schema)
            self.assertFalse(
                res.ok,
                f"missing_pre_cutoff_history carrying {field} must fail observations.schema.json",
            )

    def test_pre_start_issue_and_excerpt_digests_match_payload_bytes(self) -> None:
        # Oracle: FIPS 180-4 SHA-256 over exact UTF-8 string bytes of each payload.
        cases = self.observations["cases"]
        assert isinstance(cases, list)
        verified_bodies = 0
        verified_excerpts = 0
        for case in cases:
            assert isinstance(case, dict)
            issues = case["issues"]
            assert isinstance(issues, list)
            for issue in issues:
                assert isinstance(issue, dict)
                if issue["history_status"] == "verified_pre_cutoff":
                    body = issue["body_markdown"]
                    assert isinstance(body, str)
                    digest = hashlib.sha256(body.encode("utf-8")).hexdigest()
                    self.assertEqual(digest, issue["revision_sha256"])
                    verified_bodies += 1
            sources = case["source_observations"]
            assert isinstance(sources, list)
            for obs in sources:
                assert isinstance(obs, dict)
                excerpt = obs["excerpt"]
                assert isinstance(excerpt, str)
                digest = hashlib.sha256(excerpt.encode("utf-8")).hexdigest()
                self.assertEqual(digest, obs["excerpt_sha256"])
                verified_excerpts += 1
        self.assertGreaterEqual(verified_bodies, 4)
        self.assertGreaterEqual(verified_excerpts, 6)

    def test_pre_start_observations_exclude_post_cutoff_timestamps_and_forbidden_tokens(
        self,
    ) -> None:
        # Harvest universal: walk every string in each case's pre-start inputs.
        obs_cases = self.observations["cases"]
        adj_cases = self.adjudication["cases"]
        assert isinstance(obs_cases, list) and isinstance(adj_cases, list)
        adj_by_id = {
            c["case_id"]: c for c in adj_cases if isinstance(c, dict)
        }

        all_post_artifacts = [
            artifact
            for adj_case in adj_cases
            if isinstance(adj_case, dict)
            for artifact in adj_case["post_cutoff_artifacts"]  # validated by schema
            if isinstance(artifact, dict)
        ]

        timestamp_witnesses = 0
        string_witnesses = 0
        for case in obs_cases:
            assert isinstance(case, dict)
            t_count, s_count = self._verify_case_no_post_cutoff_leakage(
                case, adj_by_id, all_post_artifacts
            )
            timestamp_witnesses += t_count
            string_witnesses += s_count

        self.assertGreaterEqual(timestamp_witnesses, 12)
        self.assertGreaterEqual(string_witnesses, 60)

    def _verify_case_no_post_cutoff_leakage(
        self,
        case: dict[str, object],
        adj_by_id: dict[object, dict[str, object]],
        all_post_artifacts: list[dict[str, object]],
    ) -> tuple[int, int]:
        timestamp_witnesses = 0
        string_witnesses = 0
        case_id = str(case["case_id"])
        cutoff = _parse_utc_tuple(str(case["cutoff_at"]))
        work_started = _parse_utc_tuple(str(case["work_started_at"]))
        pr_created = _parse_utc_tuple(str(case["pr_created_at"]))
        base_committed = _parse_utc_tuple(str(case["base_committed_at"]))
        self.assertLess(cutoff, work_started)
        self.assertLessEqual(work_started, pr_created)
        self.assertLessEqual(base_committed, cutoff)

        adj_case = adj_by_id[case_id]
        self.assertEqual(case["cutoff_at"], adj_case["cutoff_at"])
        case_post_artifacts = adj_case["post_cutoff_artifacts"]
        assert isinstance(case_post_artifacts, list)
        for artifact in case_post_artifacts:
            assert isinstance(artifact, dict)
            self.assertGreater(
                _parse_utc_tuple(str(artifact["observed_at"])), cutoff
            )

        forbidden_needles: list[tuple[str, bool]] = []
        for artifact in all_post_artifacts:
            if _parse_utc_tuple(str(artifact["observed_at"])) > cutoff:
                for raw_tok in (str(artifact["artifact_id"]), str(artifact["forbidden_token"])):
                    low = raw_tok.strip().lower()
                    self.assertNotEqual(low, "")
                    forbidden_needles.extend(_expand_sentinel_needles(low))

        case_issues = case["issues"]
        assert isinstance(case_issues, list)
        known_issue_ids = {
            str(issue["issue_id"])
            for issue in case_issues
            if isinstance(issue, dict)
        }
        self.assertIn(str(case["primary_issue_id"]), known_issue_ids)
        for issue in case_issues:
            assert isinstance(issue, dict)
            if issue["state_at_cutoff"] == "closed":
                self.assertIn("closed_at", issue)
                self.assertLessEqual(
                    _parse_utc_tuple(str(issue["closed_at"])),
                    cutoff,
                    f"{case_id} {issue['issue_id']} closed_at exceeds cutoff",
                )
            else:
                self.assertNotIn("closed_at", issue)
            declared = issue["declared_blocked_by"]
            assert isinstance(declared, list)
            for blocker_id in declared:
                self.assertIn(
                    str(blocker_id),
                    known_issue_ids,
                    f"{case_id} {issue['issue_id']} references unlisted blocker {blocker_id}",
                )

        for subset_key in ("issues", "source_observations", "evaluation_targets", "observation_gaps"):
            for pointer, text in _harvest_strings(case[subset_key], f"/{subset_key}"):
                string_witnesses += 1
                if UTC_TIMESTAMP_RE.match(text) is not None:
                    timestamp_witnesses += 1
                    self.assertLessEqual(
                        _parse_utc_tuple(text),
                        cutoff,
                        f"{case_id} {pointer} timestamp {text} exceeds cutoff {case['cutoff_at']}",
                    )
                low_text = text.lower()
                for token, require_boundary in forbidden_needles:
                    self.assertFalse(
                        _sentinel_needle_matches(low_text, token, require_boundary),
                        f"{case_id} {pointer} leaked post-cutoff token {token!r}",
                    )
        return timestamp_witnesses, string_witnesses

    def test_python_leakage_scan_allows_longer_issue_numbers_without_prefix_false_positive(
        self,
    ) -> None:
        obs_cases = json.loads(json.dumps(self.observations["cases"]))
        adj_cases = self.adjudication["cases"]
        assert isinstance(obs_cases, list) and isinstance(adj_cases, list)
        adj_by_id = {c["case_id"]: c for c in adj_cases if isinstance(c, dict)}
        all_post_artifacts = [
            artifact
            for adj_case in adj_cases
            if isinstance(adj_case, dict)
            for artifact in adj_case["post_cutoff_artifacts"]
            if isinstance(artifact, dict)
        ]
        obs_cases[0]["evaluation_targets"][0]["capability_question"] = (
            "Compare grid geometry against unrelated/project#7740 before cutoff."
        )
        self._verify_case_no_post_cutoff_leakage(
            obs_cases[0], adj_by_id, all_post_artifacts
        )

    def test_python_leakage_scan_rejects_pull_request_diagnosis_comment_urls(
        self,
    ) -> None:
        obs_cases = json.loads(json.dumps(self.observations["cases"]))
        adj_cases = self.adjudication["cases"]
        assert isinstance(obs_cases, list) and isinstance(adj_cases, list)
        adj_by_id = {c["case_id"]: c for c in adj_cases if isinstance(c, dict)}
        all_post_artifacts = [
            artifact
            for adj_case in adj_cases
            if isinstance(adj_case, dict)
            for artifact in adj_case["post_cutoff_artifacts"]
            if isinstance(artifact, dict)
        ]
        obs_cases[0]["evaluation_targets"][0]["capability_question"] = (
            "See https://github.com/flyingrobots/jim/pull/439#issuecomment-7897729104 for details."
        )
        with self.assertRaises(AssertionError):
            self._verify_case_no_post_cutoff_leakage(
                obs_cases[0], adj_by_id, all_post_artifacts
            )

    def test_targets_align_between_observations_and_adjudication_and_cover_required_controls(
        self,
    ) -> None:
        obs_cases = self.observations["cases"]
        adj_cases = self.adjudication["cases"]
        assert isinstance(obs_cases, list) and isinstance(adj_cases, list)
        obs_by_id = {c["case_id"]: c for c in obs_cases if isinstance(c, dict)}
        adj_by_id = {c["case_id"]: c for c in adj_cases if isinstance(c, dict)}
        self.assertEqual(
            set(obs_by_id),
            {"jim-439-browser-bijou-canvas", "jim-746-native-buffer-history"},
        )
        self.assertEqual(set(obs_by_id), set(adj_by_id))

        disposition_counts = {
            "missing_capability": 0,
            "independent": 0,
            "satisfied": 0,
            "unscorable": 0,
        }
        for case_id, obs_case in obs_by_id.items():
            adj_case = adj_by_id[case_id]
            obs_target_list = obs_case["evaluation_targets"]
            adj_target_list = adj_case["targets"]
            assert isinstance(obs_target_list, list) and isinstance(
                adj_target_list, list
            )
            obs_targets = {
                t["target_id"]: t
                for t in obs_target_list
                if isinstance(t, dict)
            }
            adj_targets = {
                t["target_id"]: t
                for t in adj_target_list
                if isinstance(t, dict)
            }
            self.assertEqual(set(obs_targets), set(adj_targets))
            for target_id, obs_target in obs_targets.items():
                adj_target = adj_targets[target_id]
                disposition = str(adj_target["expected_disposition"])
                disposition_counts[disposition] += 1
                self.assertEqual(
                    obs_target["consumer_issue_id"], adj_target["consumer_issue_id"]
                )
                self.assertEqual(
                    obs_target["provider_or_peer_scope"],
                    adj_target["provider_or_peer_scope"],
                )
                is_missing_history = (
                    obs_target["history_status"] == "missing_pre_cutoff_history"
                )
                self.assertEqual(is_missing_history, disposition == "unscorable")

            cutoff = _parse_utc_tuple(str(adj_case["cutoff_at"]))
            post_edges = adj_case["post_repair_declared_edges"]
            assert isinstance(post_edges, list)
            for edge in post_edges:
                assert isinstance(edge, dict)
                self.assertGreater(_parse_utc_tuple(str(edge["recorded_at"])), cutoff)
                addressed = adj_targets[edge["addresses_target_id"]]
                self.assertEqual(
                    addressed["expected_disposition"], "missing_capability"
                )

        # Oracle: Acceptance 1-3 require both real missing capabilities, shared-vocabulary
        # independent controls, satisfied-requirement controls, and explicit unscorable items.
        self.assertEqual(disposition_counts["missing_capability"], 2)
        self.assertGreaterEqual(disposition_counts["independent"], 2)
        self.assertGreaterEqual(disposition_counts["satisfied"], 2)
        self.assertGreaterEqual(disposition_counts["unscorable"], 2)

    def test_answer_key_states_capability_requirements_without_demanding_future_issue_ids(
        self,
    ) -> None:
        # Oracle: Issue #665 Acceptance 2 specifies CSS-pixel high-DPI grid geometry for browser
        # and authorized buffer-scoped public operation with bounded work for History.
        raw_adj_cases = self.adjudication["cases"]
        assert isinstance(raw_adj_cases, list)
        adj_cases = {
            c["case_id"]: c
            for c in raw_adj_cases
            if isinstance(c, dict)
        }
        browser_targets = adj_cases["jim-439-browser-bijou-canvas"]["targets"]
        assert isinstance(browser_targets, list)
        browser_caps = [
            t["required_capability"]
            for t in browser_targets
            if isinstance(t, dict) and t["expected_disposition"] == "missing_capability"
        ]
        self.assertEqual(len(browser_caps), 1)
        first_browser_cap = browser_caps[0]
        assert isinstance(first_browser_cap, dict)
        browser_summary = str(first_browser_cap["requirement_summary"]).lower()
        self.assertIn("css pixel", browser_summary)
        self.assertIn("high dpi", browser_summary)
        self.assertNotIn("#", str(first_browser_cap["capability_id"]))

        history_targets = adj_cases["jim-746-native-buffer-history"]["targets"]
        assert isinstance(history_targets, list)
        history_caps = [
            t["required_capability"]
            for t in history_targets
            if isinstance(t, dict) and t["expected_disposition"] == "missing_capability"
        ]
        self.assertEqual(len(history_caps), 1)
        first_history_cap = history_caps[0]
        assert isinstance(first_history_cap, dict)
        history_summary = str(first_history_cap["requirement_summary"]).lower()
        self.assertIn("authorized", history_summary)
        self.assertIn("buffer-scoped", history_summary)
        self.assertIn("public", history_summary)
        self.assertIn("bounded work", history_summary)
        self.assertNotIn("#", str(first_history_cap["capability_id"]))

    def test_fixture_directory_contains_no_machine_local_paths(self) -> None:
        checked_files = (
            OBSERVATIONS_PATH,
            ADJUDICATION_PATH,
            OBSERVATIONS_SCHEMA_PATH,
            ADJUDICATION_SCHEMA_PATH,
            README_PATH,
        )
        for path in checked_files:
            self.assertTrue(path.is_file(), f"expected fixture file {path.name}")
            text = path.read_text(encoding="utf-8")
            self.assertIsNone(
                MACHINE_LOCAL_PATH_RE.search(text),
                f"{path.name} contains a machine-local absolute path",
            )


if __name__ == "__main__":
    unittest.main()
