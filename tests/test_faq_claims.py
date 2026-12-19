"""Published FAQ claims that must match shipped Taskalisk behaviour."""
import pathlib
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[1]
FAQ = ROOT / "docs" / "FAQ.md"


class FaqClaimsTest(unittest.TestCase):
    def setUp(self):
        self.text = FAQ.read_text(encoding="utf-8")

    def test_ranking_is_described_as_a_weighted_sum(self):
        self.assertNotIn(
            "ensures in-flight work dominates downstream fan-out",
            self.text,
        )
        self.assertIn("weighted sum", self.text)
        self.assertNotIn("### Why do in-flight tasks rank first?", self.text)

    def test_planning_starts_in_the_project_checkout(self):
        self.assertIn("project checkout", self.text)

    def test_binary_and_skills_use_the_same_approved_revision(self):
        self.assertIn("same approved revision", self.text)

    def test_create_does_not_claim_general_enterprise_support(self):
        self.assertNotIn(
            "GitHub Enterprise is supported through `gh`",
            self.text,
        )
        self.assertIn("`taskalisk create`", self.text)
        self.assertIn("GH_HOST", self.text)

    def test_bundle_sharing_warns_that_issue_bodies_remain(self):
        self.assertIn("issue bodies", self.text)
        self.assertNotIn(
            "share a redacted snapshot of a graph bug without granting live repository access",
            self.text,
        )

    def test_views_render_does_not_claim_a_github_write(self):
        self.assertNotIn(
            "`views` (updating a generated view comment)",
            self.text,
        )
        self.assertIn("`views render`", self.text)

    def test_read_scope_includes_the_published_allowlist(self):
        self.assertIn(".taskalisk/scope.toml", self.text)


if __name__ == "__main__":
    unittest.main()
