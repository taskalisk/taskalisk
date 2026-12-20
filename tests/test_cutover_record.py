"""Regression checks for the published-release README instructions."""

import pathlib
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[1]
README = (ROOT / "README.md").read_text(encoding="utf-8")


def section(text, heading, next_heading):
    start = text.index(heading)
    end = text.index(next_heading, start + len(heading))
    return text[start:end]


class PublishedReleaseReadmeTest(unittest.TestCase):
    def test_readme_published_release_build_names_unprefixed_version_and_ref(self):
        build = section(README, "## Build a release archive", "## Test the workspace")
        self.assertIn(
            "without the leading `v`",
            build,
            "README release build omits that --version has no leading v",
        )
        self.assertIn(
            "--ref",
            build,
            "README release build omits --ref for the source revision",
        )

    def test_readme_opening_does_not_require_both_skills_from_the_current_archive(self):
        opening = section(README, "# Taskalisk", "## Build from source")
        self.assertNotIn(
            "install both from a verified release archive",
            opening,
            "README opening tells the reader to install both skills from the current archive",
        )
        self.assertIn("v2.1.2", opening)


if __name__ == "__main__":
    unittest.main()
