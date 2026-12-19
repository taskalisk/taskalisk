"""scripts/release_changelog.py: changelog entries live in pull request bodies, a CI check enforces them, and the
release script writes the release section from them (flyingrobots/taskalisk#254)."""
import base64
import importlib.util
import json
import os
import pathlib
import re
import subprocess
import sys
import tempfile
import textwrap
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "scripts" / "release_changelog.py"
SPEC = importlib.util.spec_from_file_location("release_changelog", SCRIPT)
changelog = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = changelog  # dataclasses resolve string annotations through sys.modules
SPEC.loader.exec_module(changelog)

FIXTURES = ROOT / "tests" / "fixtures" / "changelog"
WORKFLOW = ROOT / ".github" / "workflows" / "changelog.yml"
RELEASE_WORKFLOW = ROOT / ".github" / "workflows" / "release.yml"
TEMPLATE = ROOT / ".github" / "pull_request_template.md"
REPO = "flyingrobots/taskalisk"
Entry = changelog.Entry
PullRequest = changelog.PullRequest


def body(*lines):
    return "\n".join(lines) + "\n"


def run_script(args, *, env=None, cwd=None):
    """Run the script as CI and a maintainer do: a separate interpreter, no shell."""
    full_env = {"PATH": os.environ.get("PATH", ""), "LC_ALL": "C.UTF-8"}
    full_env.update(env or {})
    return subprocess.run([sys.executable, str(SCRIPT)] + list(args), env=full_env, cwd=cwd,
                          capture_output=True, text=True, timeout=60, check=False)


class ParseChangelog(unittest.TestCase):
    """The grammar of the `## Changelog` section (CONTRIBUTING.md, How a change lands)."""

    def assert_refused(self, text, *fragments):
        with self.assertRaises(changelog.ChangelogError) as caught:
            changelog.parse_changelog(text)
        for fragment in fragments:
            self.assertIn(fragment, str(caught.exception))
        return str(caught.exception)

    def test_one_entry_is_its_tag_and_text(self):
        entries = changelog.parse_changelog(body(
            "Closes flyingrobots/taskalisk#9", "", "## Changelog", "",
            "- Added: `taskalisk widgets` lists widgets (flyingrobots/taskalisk#9)"))
        self.assertEqual(entries, (Entry("Added", "`taskalisk widgets` lists widgets (flyingrobots/taskalisk#9)"),))

    def test_none_is_a_valid_section_with_no_entries(self):
        self.assertEqual(changelog.parse_changelog(body("## Changelog", "", "none")), ())

    def test_two_entries_keep_their_order(self):
        entries = changelog.parse_changelog(body(
            "## Changelog", "- Fixed: a crash (acme/tool#4)", "- Changed: the default port (flyingrobots/taskalisk#5)"))
        self.assertEqual(entries, (Entry("Fixed", "a crash (acme/tool#4)"),
                                   Entry("Changed", "the default port (flyingrobots/taskalisk#5)")))

    def test_a_body_without_the_section_is_refused_with_what_to_add(self):
        message = self.assert_refused(body("Closes flyingrobots/taskalisk#9", "", "Some prose."),
                                      "no `## Changelog` section")
        # The message is the instruction a contributor follows: the heading, an entry and the `none` form.
        self.assertIn("## Changelog", message)
        self.assertIn("- Added: ", message)
        self.assertIn("none", message)

    def test_an_empty_body_is_refused(self):
        self.assert_refused("", "no `## Changelog` section")

    def test_an_unknown_tag_is_refused_and_named(self):
        self.assert_refused(body("## Changelog", "- Removed: the old flag (flyingrobots/taskalisk#9)"),
                            "`Removed`", "Added, Changed or Fixed")

    def test_a_lowercase_tag_is_refused(self):
        self.assert_refused(body("## Changelog", "- added: the flag (flyingrobots/taskalisk#9)"), "`added`")

    def test_an_entry_without_an_issue_reference_is_refused(self):
        self.assert_refused(body("## Changelog", "- Fixed: a crash in #12"), "owner/repo#N")

    def test_an_entry_with_no_text_is_refused(self):
        self.assert_refused(body("## Changelog", "- Fixed:"), "owner/repo#N")

    def test_a_line_that_is_not_an_entry_is_refused_and_quoted(self):
        self.assert_refused(body("## Changelog", "Fixed a crash (flyingrobots/taskalisk#9)"),
                            "line 2", "Fixed a crash (flyingrobots/taskalisk#9)")

    def test_none_with_entries_is_refused(self):
        self.assert_refused(body("## Changelog", "none", "- Fixed: a crash (flyingrobots/taskalisk#9)"), "`none`")

    def test_a_section_of_only_comments_is_refused_as_empty(self):
        self.assert_refused(body("## Changelog", "", "<!-- - Added: an example (owner/repo#1) -->", ""), "empty")

    def test_two_sections_are_refused(self):
        self.assert_refused(body("## Changelog", "none", "", "## Changelog", "none"), "2 `## Changelog` sections")

    def test_crlf_and_lf_bodies_parse_alike(self):
        lf = body("Text.", "", "## Changelog", "", "- Fixed: a crash (flyingrobots/taskalisk#9)", "", "## Notes", "x")
        self.assertEqual(changelog.parse_changelog(lf.replace("\n", "\r\n")), changelog.parse_changelog(lf))
        self.assertEqual(len(changelog.parse_changelog(lf)), 1)

    def test_the_section_ends_at_the_next_heading(self):
        entries = changelog.parse_changelog(body(
            "## Changelog", "none", "", "### Test plan", "- Removed: not an entry"))
        self.assertEqual(entries, ())

    def test_a_heading_inside_a_backtick_fence_does_not_count(self):
        self.assert_refused(body("Example:", "```markdown", "## Changelog", "none", "```"),
                            "no `## Changelog` section")

    def test_a_heading_inside_a_tilde_fence_does_not_count(self):
        self.assert_refused(body("~~~~", "## Changelog", "none", "```", "still fenced", "~~~~"),
                            "no `## Changelog` section")

    def test_a_fenced_example_beside_the_real_section_is_ignored(self):
        entries = changelog.parse_changelog(body(
            "```", "## Changelog", "- Removed: example", "```", "", "## Changelog", "- Fixed: x (flyingrobots/taskalisk#9)"))
        self.assertEqual(entries, (Entry("Fixed", "x (flyingrobots/taskalisk#9)"),))

    def test_a_heading_inside_a_comment_does_not_end_the_section(self):
        entries = changelog.parse_changelog(body(
            "## Changelog", "<!--", "## Notes", "-->", "- Fixed: x (flyingrobots/taskalisk#9)"))
        self.assertEqual(entries, (Entry("Fixed", "x (flyingrobots/taskalisk#9)"),))

    def test_a_section_only_inside_a_comment_does_not_count(self):
        self.assert_refused(body("Text.", "<!--", "## Changelog", "none", "-->"), "no `## Changelog` section")

    def test_a_fence_opener_inside_a_comment_opens_nothing(self):
        entries = changelog.parse_changelog(body("<!--", "```", "-->", "## Changelog", "none"))
        self.assertEqual(entries, ())

    def test_a_comment_opener_inside_a_fence_hides_nothing(self):
        entries = changelog.parse_changelog(body("```", "<!--", "```", "## Changelog", "none", "<!-- -->"))
        self.assertEqual(entries, ())

    def test_an_indented_heading_is_code_not_a_section(self):
        self.assert_refused(body("    ## Changelog", "    none"), "no `## Changelog` section")

    def test_comment_marker_inside_inline_code_stays_literal(self):
        entries = changelog.parse_changelog(body(
            "## Changelog", "", "- Fixed: render the literal `<!--` marker (flyingrobots/taskalisk#9)"))
        self.assertEqual(entries, (Entry("Fixed", "render the literal `<!--` marker (flyingrobots/taskalisk#9)"),))

    def test_the_section_ends_at_a_setext_heading(self):
        for underline in ("---------", "========="):
            with self.subTest(underline=underline):
                entries = changelog.parse_changelog(body(
                    "## Changelog", "", "none", "", "Test plan", underline, "", "- Removed: not an entry"))
                self.assertEqual(entries, ())


class CheckCommand(unittest.TestCase):
    """The command the workflow runs: `check --body-env PR_BODY` on the body from the event payload."""

    def test_a_valid_body_passes(self):
        result = run_script(["check", "--body-env", "PR_BODY"],
                            env={"PR_BODY": body("## Changelog", "- Fixed: x (flyingrobots/taskalisk#9)")})
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_a_none_body_passes(self):
        result = run_script(["check", "--body-env", "PR_BODY"], env={"PR_BODY": body("## Changelog", "none")})
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_a_body_without_the_section_fails_saying_what_to_add(self):
        result = run_script(["check", "--body-env", "PR_BODY"], env={"PR_BODY": "Closes flyingrobots/taskalisk#9\n"})
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("no `## Changelog` section", result.stdout)
        self.assertIn("- Added: ", result.stdout)

    def test_every_fixture_pull_request_body_passes(self):
        for number in (301, 302, 303):
            with self.subTest(pull=number):
                pull = json.loads((FIXTURES / "pulls" / f"{number}.json").read_text(encoding="utf-8"))
                result = run_script(["check", "--body-env", "PR_BODY"], env={"PR_BODY": pull["body"]})
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_an_unset_variable_is_an_empty_body_and_fails(self):
        # GitHub sends a null body as an empty string; an unset variable is the same missing section.
        result = run_script(["check", "--body-env", "PR_BODY"])
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("no `## Changelog` section", result.stdout)

    def test_help_names_both_commands(self):
        result = run_script(["--help"])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("check", result.stdout)
        self.assertIn("release", result.stdout)


class Workflow(unittest.TestCase):
    """.github/workflows/changelog.yml: the CI check cannot be steered by the pull request it judges."""

    def text(self):
        """The workflow without its comment lines, which may name what it must not use."""
        lines = WORKFLOW.read_text(encoding="utf-8").splitlines(keepends=True)
        return "".join(line for line in lines if not line.lstrip().startswith("#"))

    def test_runs_on_pull_request_for_body_edits_and_pushes(self):
        text = self.text()
        self.assertRegex(text, r"(?m)^  pull_request:\n    types: \[opened, edited, synchronize, reopened\]$")
        self.assertNotIn("pull_request_target", text)
        self.assertNotIn("workflow_run", text)

    def test_requests_only_contents_read(self):
        text = self.text()
        self.assertRegex(text, r"(?m)^permissions:\n  contents: read\n(?!  )")
        self.assertEqual(len(re.findall(r"(?m)^\s*permissions:", text)), 1, "one permissions block, at the top")

    def test_the_body_reaches_the_script_only_through_the_environment(self):
        text = self.text()
        self.assertIn("PR_BODY: ${{ github.event.pull_request.body }}", text)
        self.assertEqual(text.count("github.event.pull_request.body"), 1)
        run_blocks = re.findall(r"(?ms)^ +run: \|\n(.*?)(?=^ +- |\Z)", text)
        run_lines = re.findall(r"(?m)^ +run: (?!\|)(.*)$", text)
        self.assertTrue(run_blocks or run_lines)
        for script in run_blocks + run_lines:
            self.assertNotIn("${{", script, "no expression is interpolated into a shell script")
        self.assertIn("check --body-env PR_BODY", text)

    def test_the_checker_comes_from_the_default_branch(self):
        text = self.text()
        self.assertIn("ref: ${{ github.event.repository.default_branch }}", text)
        self.assertNotIn("head.sha", text)
        self.assertNotIn("head.ref", text)

    def test_actions_are_pinned_by_commit_and_hold_no_credentials(self):
        text = self.text()
        uses = re.findall(r"(?m)^\s*(?:- )?uses: (\S+)", text)
        self.assertTrue(uses)
        for action in uses:
            self.assertRegex(action, r"^[\w.-]+/[\w.-]+@[0-9a-f]{40}$")
        self.assertEqual(text.count("persist-credentials: false"), len(uses))


class ReleaseWorkflow(unittest.TestCase):
    """.github/workflows/release.yml: a person starts it; it opens the release pull request and never pushes to main."""

    def text(self):
        lines = RELEASE_WORKFLOW.read_text(encoding="utf-8").splitlines(keepends=True)
        return "".join(line for line in lines if not line.lstrip().startswith("#"))

    def test_runs_only_when_started_by_hand_with_a_version(self):
        text = self.text()
        self.assertRegex(text, r"(?m)^on:\n  workflow_dispatch:\n    inputs:\n      version:\n")
        self.assertNotRegex(text, r"(?m)^  (push|pull_request|pull_request_target|schedule|workflow_run):")

    def test_permissions_are_none_by_default_and_exactly_what_the_job_needs(self):
        text = self.text()
        self.assertRegex(text, r"(?m)^permissions: \{\}$")
        self.assertRegex(text, r"(?m)^    permissions:\n      contents: write\n      pull-requests: write\n(?!      )")
        self.assertEqual(len(re.findall(r"(?m)^\s*permissions:", text)), 2)

    def test_the_version_reaches_the_shell_only_through_the_environment_and_is_validated(self):
        text = self.text()
        self.assertIn("VERSION: ${{ inputs.version }}", text)
        for script in re.findall(r"(?ms)^ +run: \|\n(.*?)(?=^ +- |\Z)", text) + re.findall(r"(?m)^ +run: (?!\|)(.*)$", text):
            self.assertNotIn("${{", script)
        self.assertIn('[[ "$VERSION" =~ ^[0-9]+\\.[0-9]+\\.[0-9]+$ ]]', text)

    def test_it_opens_a_pull_request_and_never_pushes(self):
        text = self.text()
        self.assertIn('release --version "$VERSION" --open-pr', text)
        self.assertNotIn("git push", text)
        self.assertIn("GH_TOKEN: ${{ github.token }}", text)

    def test_it_reads_the_whole_history_of_the_default_branch_without_stored_credentials(self):
        text = self.text()
        self.assertIn("ref: ${{ github.event.repository.default_branch }}", text)
        self.assertIn("fetch-depth: 0", text)
        uses = re.findall(r"(?m)^\s*(?:- )?uses: (\S+)", text)
        self.assertTrue(uses)
        for action in uses:
            self.assertRegex(action, r"^[\w.-]+/[\w.-]+@[0-9a-f]{40}$")
        self.assertEqual(text.count("persist-credentials: false"), len(uses))


class PullRequestTemplate(unittest.TestCase):
    """.github/pull_request_template.md asks for the section and does not pass the check unfilled."""

    def test_the_template_has_the_section_with_the_grammar(self):
        text = TEMPLATE.read_text(encoding="utf-8")
        self.assertIn("\n## Changelog\n", text)
        for word in ("Added", "Changed", "Fixed", "none", "owner/repo#N"):
            self.assertIn(word, text)

    def test_an_unfilled_template_fails_the_check(self):
        with self.assertRaises(changelog.ChangelogError):
            changelog.parse_changelog(TEMPLATE.read_text(encoding="utf-8"))


class Docs(unittest.TestCase):
    """CONTRIBUTING.md, AGENTS.md and the execute skill say where an entry goes."""

    def test_each_names_the_pull_request_body_section(self):
        for path in ("CONTRIBUTING.md", "AGENTS.md", "skills/taskalisk-execute/SKILL.md"):
            with self.subTest(path=path):
                self.assertIn("## Changelog", (ROOT / path).read_text(encoding="utf-8"))

    def test_unreleased_points_to_pull_request_bodies(self):
        text = (ROOT / "CHANGELOG.md").read_text(encoding="utf-8")
        unreleased = text.split("## Unreleased", 1)[1].split("\n## ", 1)[0]
        self.assertIn("release workflow", unreleased)
        self.assertIn("## Changelog", unreleased)
        self.assertNotIn("written before that change", unreleased)

    def test_contributing_documents_release_pr_workflow_approval(self):
        text = (ROOT / "CONTRIBUTING.md").read_text(encoding="utf-8")
        releases = text.split("## Releases", 1)[1].split("\n## ", 1)[0]
        self.assertIn("approve", releases.lower())

    def test_release_pr_body_warns_against_merging_when_base_advances(self):
        self.assertIn("{commit}", changelog.RELEASE_PR_BODY)
        self.assertIn("{base}", changelog.RELEASE_PR_BODY)
        self.assertIn("regenerate", changelog.RELEASE_PR_BODY.lower())


def pull(number, entries_body, *, login="maintainer-a", association="OWNER"):
    return PullRequest(number=number, body=entries_body, login=login, association=association)


class RenderRelease(unittest.TestCase):
    """The release section built from parsed pull requests."""

    def render(self, pulls):
        return changelog.render_release(pulls, repo=REPO, version="2.2.0", date="2026-12-05")

    def test_an_outside_contributor_is_credited_by_login(self):
        for association in ("CONTRIBUTOR", "FIRST_TIME_CONTRIBUTOR", "FIRST_TIMER", "NONE"):
            with self.subTest(association=association):
                release = self.render([pull(7, body("## Changelog", "- Fixed: x (flyingrobots/taskalisk#6)"),
                                            login="octo-friend", association=association)])
                self.assertIn("- Fixed: x (flyingrobots/taskalisk#6). Pull request flyingrobots/taskalisk#7. "
                              "Contributed by @octo-friend.\n", release.text)

    def test_a_collaborator_is_not_credited(self):
        for association in ("OWNER", "MEMBER", "COLLABORATOR"):
            with self.subTest(association=association):
                release = self.render([pull(7, body("## Changelog", "- Fixed: x (flyingrobots/taskalisk#6)"),
                                            association=association)])
                self.assertNotIn("Contributed by", release.text)

    def test_a_pull_request_without_a_valid_section_is_a_problem(self):
        release = self.render([pull(8, "no section\n"), pull(9, body("## Changelog", "none"))])
        self.assertEqual(len(release.problems), 1)
        self.assertIn("flyingrobots/taskalisk#8", release.problems[0])
        self.assertIn("no `## Changelog` section", release.problems[0])

    def test_a_pull_request_and_its_revert_in_one_range_are_both_left_out(self):
        reverted = pull(10, body("## Changelog", "- Added: the widget (flyingrobots/taskalisk#3)"))
        revert = pull(11, body("Reverts flyingrobots/taskalisk#10", "", "## Changelog",
                               "- Fixed: undo (flyingrobots/taskalisk#3)"))
        kept = pull(12, body("## Changelog", "- Fixed: kept (flyingrobots/taskalisk#4)"))
        release = self.render([reverted, revert, kept])
        self.assertNotIn("the widget", release.text)
        self.assertNotIn("undo", release.text)
        self.assertIn("kept", release.text)
        self.assertEqual(release.problems, ())
        self.assertTrue(any("#10" in n and "#11" in n for n in release.notices), release.notices)

    def test_historical_repository_revert_marker_pairs_after_repository_move(self):
        reverted = pull(10, body("## Changelog", "- Added: the widget (flyingrobots/taskalisk#3)"))
        revert = pull(11, body("Reverts flyingrobots/taskalisk#10", "", "## Changelog",
                               "- Fixed: undo (flyingrobots/taskalisk#3)"))
        foreign = pull(12, body("Reverts acme/tool#13", "", "## Changelog",
                                "- Fixed: unrelated revert marker (taskalisk/taskalisk#4)"))
        target_of_foreign = pull(13, body("## Changelog", "- Added: kept feature (taskalisk/taskalisk#5)"))
        release = changelog.render_release([target_of_foreign, foreign, revert, reverted],
                                           repo="taskalisk/taskalisk", version="2.3.0", date="2026-12-15")
        self.assertEqual(release.problems, ())
        self.assertEqual(release.notices, ("taskalisk/taskalisk#10 is reverted by taskalisk/taskalisk#11 in "
                                           "this range; neither is listed.",))
        self.assertNotIn("the widget", release.text)
        self.assertNotIn("undo", release.text)
        self.assertIn("unrelated revert marker", release.text)
        self.assertIn("kept feature", release.text)

        other_repo = changelog.render_release([revert, reverted], repo="other/repo",
                                              version="2.3.0", date="2026-12-15")
        self.assertEqual(other_repo.notices, ())
        self.assertIn("the widget", other_repo.text)

    def test_a_reverts_line_inside_a_fence_or_comment_reverts_nothing(self):
        for wrapper in (("```text", "```"), ("<!--", "-->")):
            with self.subTest(wrapper=wrapper[0]):
                original = pull(10, body("## Changelog", "- Added: the widget (flyingrobots/taskalisk#3)"))
                example = pull(11, body("GitHub writes this line:", wrapper[0], "Reverts flyingrobots/taskalisk#10",
                                        wrapper[1], "", "## Changelog", "- Fixed: the example (flyingrobots/taskalisk#4)"))
                release = self.render([original, example])
                self.assertIn("the widget", release.text)
                self.assertIn("the example", release.text)
                self.assertEqual(release.notices, ())

    def test_a_reverted_revert_in_one_range_is_a_problem(self):
        original = pull(10, body("## Changelog", "- Added: the widget (flyingrobots/taskalisk#3)"))
        revert = pull(11, body("Reverts flyingrobots/taskalisk#10", "", "## Changelog", "none"))
        again = pull(12, body("Reverts flyingrobots/taskalisk#11", "", "## Changelog", "none"))
        release = self.render([original, revert, again])
        self.assertEqual(len(release.problems), 1, release.problems)
        self.assertIn("flyingrobots/taskalisk#11 reverts flyingrobots/taskalisk#10", release.problems[0])
        self.assertIn("remove `Reverts flyingrobots/taskalisk#11` from flyingrobots/taskalisk#12's body",
                      release.problems[0])

    def test_an_invalid_reverted_pull_request_is_still_a_problem(self):
        invalid = pull(10, "No section.\n")
        revert = pull(11, body("Reverts flyingrobots/taskalisk#10", "", "## Changelog", "none"))
        release = self.render([invalid, revert])
        self.assertEqual(len(release.problems), 1, release.problems)
        self.assertIn("flyingrobots/taskalisk#10", release.problems[0])
        self.assertIn("no `## Changelog` section", release.problems[0])

    def test_a_revert_of_an_earlier_release_keeps_its_own_entries(self):
        revert = pull(11, body("Reverts flyingrobots/taskalisk#2", "", "## Changelog",
                               "- Changed: the widget is gone again (flyingrobots/taskalisk#3)"))
        self.assertIn("the widget is gone again", self.render([revert]).text)

    def test_lines_keep_merge_order_newest_first_and_body_order_within(self):
        # Merge order, not number order: #19 merged after #21 here. The maintainer's design (flyingrobots/taskalisk#254):
        # chronological, newest at the top, each line keeping its tag.
        newest = pull(19, body("## Changelog", "- Fixed: a (o/r#1)", "- Added: a2 (o/r#1)"))
        older = pull(21, body("## Changelog", "- Fixed: b (o/r#1)"))
        lines = [line for line in self.render([newest, older]).text.splitlines() if line.startswith("- ")]
        self.assertEqual(lines, ["- Fixed: a (o/r#1). Pull request flyingrobots/taskalisk#19.",
                                 "- Added: a2 (o/r#1). Pull request flyingrobots/taskalisk#19.",
                                 "- Fixed: b (o/r#1). Pull request flyingrobots/taskalisk#21."])
        self.assertEqual([line for line in self.render([older, newest]).text.splitlines() if line.startswith("- ")],
                         lines[2:] + lines[:2])
        self.assertNotIn("###", self.render([newest, older]).text)

    def test_a_pull_request_from_before_the_check_is_listed_by_title_with_the_note(self):
        legacy = changelog.LegacyPull(number=5, title="an old change")
        text = self.render([pull(6, body("## Changelog", "none")), legacy]).text
        self.assertIn("- flyingrobots/taskalisk#5: an old change\n", text)
        self.assertIn(changelog.LEGACY_NOTE, text)


def git(cwd, *args):
    env = {"PATH": os.environ.get("PATH", ""), "HOME": str(cwd), "GIT_CONFIG_GLOBAL": os.devnull,
           "GIT_CONFIG_SYSTEM": os.devnull, "GIT_AUTHOR_NAME": "Test", "GIT_AUTHOR_EMAIL": "test@example.invalid",
           "GIT_COMMITTER_NAME": "Test", "GIT_COMMITTER_EMAIL": "test@example.invalid",
           "GIT_AUTHOR_DATE": "2026-12-01T12:00:00Z", "GIT_COMMITTER_DATE": "2026-12-01T12:00:00Z"}
    return subprocess.run(["git"] + list(args), cwd=cwd, env=env, capture_output=True, text=True, timeout=30,
                          check=True).stdout


FAKE_GH = textwrap.dedent("""\
    #!/bin/sh
    # A fake `gh` for release tests: `gh api repos/OWNER/REPO/pulls/N` answers from $FAKE_PULLS_DIR/N.json.
    printf '%s\\n' "$*" >> "$FAKE_GH_CALLS"
    if [ -n "$FAKE_GH_FAIL" ]; then echo "gh: API rate limit exceeded (HTTP 403)" >&2; exit 1; fi
    if [ -n "$FAKE_GH_REF_EXISTS" ] && [ "$2" = -X ] && [ "$3" = POST ] && [ "$4" = "repos/OWNER_REPO/git/refs" ]; then
      echo "gh: Reference already exists (HTTP 422)" >&2
      exit 1
    fi
    # A write: `gh api -X METHOD PATH --input -`. Its JSON input is kept for the test, numbered in call order.
    if [ "$1" = api ] && [ "$2" = -X ] && [ "$#" -eq 6 ] && [ "$5" = --input ] && [ "$6" = - ]; then
      count=$(wc -l < "$FAKE_GH_CALLS" | tr -d ' ')
      cat > "$FAKE_GH_CALLS.$count.json"
      echo '{"html_url": "https://github.com/OWNER_REPO/pull/999", "number": 999}'
      exit 0
    fi
    [ "$1" = api ] && [ "$#" -eq 2 ] || { echo "fake gh: unexpected call" >&2; exit 2; }
    case "$2" in
      repos/OWNER_REPO/pulls/*) number="${2#repos/OWNER_REPO/pulls/}" ;;
      *) echo "fake gh: unexpected path" >&2; exit 2 ;;
    esac
    [ -f "$FAKE_PULLS_DIR/$number.json" ] || { echo "gh: Not Found (HTTP 404)" >&2; exit 1; }
    cat "$FAKE_PULLS_DIR/$number.json"
    """)


def add_check(repo):
    """Stage the Changelog workflow: a pull request merged with it on the branch must carry a section."""
    (repo / ".github" / "workflows").mkdir(parents=True)
    (repo / ".github" / "workflows" / "changelog.yml").write_text("name: Changelog\n", encoding="utf-8")
    git(repo, "add", ".github/workflows/changelog.yml")


class ReleaseCommand(unittest.TestCase):
    """`release` end to end: a repository with tagged history, merged pull requests and a fake `gh`."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        tmp = pathlib.Path(self.tmp.name)
        self.repo = tmp / "repo"
        self.repo.mkdir()
        self.calls = tmp / "calls.log"
        self.calls.write_text("", encoding="utf-8")
        self.gh = tmp / "gh"
        self.gh.write_text(FAKE_GH.replace("OWNER_REPO", REPO), encoding="utf-8")
        self.gh.chmod(0o755)
        self.build_history()

    def build_history(self):
        """v1.0.0, then #301 as a merge commit whose branch holds a `(#999)` commit, #302 squashed, #303 merged."""
        r = self.repo
        git(r, "init", "-q", "-b", "main")
        (r / "CHANGELOG.md").write_text("# Changelog\n\n## Unreleased\n\nSee pull request bodies.\n\n"
                                        "## 1.0.0 - 2026-11-01\n\n### Added\n\n- The start.\n", encoding="utf-8")
        add_check(r)
        git(r, "add", "CHANGELOG.md")
        git(r, "commit", "-q", "-m", "Release 1.0.0")
        git(r, "tag", "v1.0.0")
        git(r, "checkout", "-q", "-b", "task/290")
        git(r, "commit", "-q", "--allow-empty", "-m", "Tidy a branch commit (#999)")
        git(r, "checkout", "-q", "main")
        git(r, "commit", "-q", "--allow-empty", "-m", "Advance main")
        git(r, "merge", "-q", "--no-ff", "-m", "Merge pull request #301: list the widgets of a plan", "task/290")
        git(r, "commit", "-q", "--allow-empty", "-m", "Fix the install command in the README (#302)")
        git(r, "commit", "-q", "--allow-empty", "-m", "Merge pull request #303: rename an internal module")

    def release(self, *extra, fail=False):
        env = {"FAKE_PULLS_DIR": str(FIXTURES / "pulls"), "FAKE_GH_CALLS": str(self.calls)}
        if fail:
            env["FAKE_GH_FAIL"] = "1"
        return run_script(["release", "--version", "2.2.0", "--date", "2026-12-05", "--repo", REPO,
                           "--gh", str(self.gh)] + list(extra), env=env, cwd=self.repo)

    def test_three_fixture_pull_requests_write_the_golden_section(self):
        # Oracle: change detection; tests/fixtures/changelog/release-2.2.0.md was written by hand from the three
        # fixture bodies and the grammar, then read against the output.
        result = self.release()
        self.assertEqual(result.returncode, 0, result.stderr)
        golden = (FIXTURES / "release-2.2.0.md").read_text(encoding="utf-8")
        self.assertEqual(result.stdout, golden)

    def test_each_pull_request_is_read_once_and_only_first_parent_merges_count(self):
        self.release()
        calls = self.calls.read_text(encoding="utf-8").splitlines()
        self.assertEqual(sorted(calls), [f"api repos/{REPO}/pulls/{n}" for n in (301, 302, 303)])

    def test_an_api_failure_fails_loudly_and_writes_nothing(self):
        before = (self.repo / "CHANGELOG.md").read_bytes()
        result = self.release("--write", fail=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("HTTP 403", result.stderr)
        self.assertIn(f"{REPO}#30", result.stderr)
        self.assertEqual((self.repo / "CHANGELOG.md").read_bytes(), before)
        self.assertEqual(len(self.calls.read_text(encoding="utf-8").splitlines()), 1, "stops at the first failure")

    def test_write_inserts_the_section_above_the_last_release(self):
        result = self.release("--write")
        self.assertEqual(result.returncode, 0, result.stderr)
        text = (self.repo / "CHANGELOG.md").read_text(encoding="utf-8")
        golden = (FIXTURES / "release-2.2.0.md").read_text(encoding="utf-8")
        self.assertEqual(text, "# Changelog\n\n## Unreleased\n\nSee pull request bodies.\n\n" + golden +
                         "\n## 1.0.0 - 2026-11-01\n\n### Added\n\n- The start.\n")

    def test_write_refuses_a_version_already_released(self):
        first = self.release("--write")
        self.assertEqual(first.returncode, 0, first.stderr)
        after_first = (self.repo / "CHANGELOG.md").read_bytes()
        second = self.release("--write")
        self.assertEqual(second.returncode, 1)
        self.assertIn("2.2.0", second.stderr)
        self.assertEqual((self.repo / "CHANGELOG.md").read_bytes(), after_first)

    def test_without_write_the_changelog_is_untouched(self):
        before = (self.repo / "CHANGELOG.md").read_bytes()
        self.release()
        self.assertEqual((self.repo / "CHANGELOG.md").read_bytes(), before)

    def test_a_merged_pull_request_without_a_section_fails_the_release_and_is_named(self):
        git(self.repo, "commit", "-q", "--allow-empty", "-m", "Merge pull request #304: skipped the check")
        tmp = pathlib.Path(self.tmp.name) / "pulls"
        tmp.mkdir()
        for path in (FIXTURES / "pulls").glob("*.json"):
            (tmp / path.name).write_text(path.read_text(encoding="utf-8"), encoding="utf-8")
        (tmp / "304.json").write_text(json.dumps({"number": 304, "body": "No section.", "merged_at": "2026-12-02T00:00:00Z",
                                                  "user": {"login": "maintainer-a"}, "author_association": "OWNER"}),
                                      encoding="utf-8")
        result = run_script(["release", "--version", "2.2.0", "--date", "2026-12-05", "--repo", REPO, "--gh",
                             str(self.gh), "--write"],
                            env={"FAKE_PULLS_DIR": str(tmp), "FAKE_GH_CALLS": str(self.calls)}, cwd=self.repo)
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn(f"{REPO}#304", result.stderr)
        self.assertIn("no `## Changelog` section", result.stderr)
        self.assertNotIn("2.2.0", (self.repo / "CHANGELOG.md").read_text(encoding="utf-8"))

    def test_open_pr_commits_to_a_release_branch_and_opens_the_pull_request(self):
        head = git(self.repo, "rev-parse", "HEAD").strip()
        result = self.release("--open-pr")
        self.assertEqual(result.returncode, 0, result.stderr)
        calls = self.calls.read_text(encoding="utf-8").splitlines()
        self.assertEqual(calls[3:], [f"api -X POST repos/{REPO}/git/refs --input -",
                                     f"api -X PUT repos/{REPO}/contents/CHANGELOG.md --input -",
                                     f"api -X POST repos/{REPO}/pulls --input -"])
        ref, commit, opened = (json.loads(pathlib.Path(f"{self.calls}.{n}.json").read_text(encoding="utf-8"))
                               for n in (4, 5, 6))
        self.assertEqual(ref, {"ref": "refs/heads/release/v2.2.0", "sha": head})
        self.assertEqual(commit["branch"], "release/v2.2.0")
        self.assertEqual(commit["sha"], git(self.repo, "rev-parse", "HEAD:CHANGELOG.md").strip())
        written = (self.repo / "CHANGELOG.md").read_text(encoding="utf-8")
        self.assertEqual(base64.b64decode(commit["content"]).decode("utf-8"), written)
        self.assertIn((FIXTURES / "release-2.2.0.md").read_text(encoding="utf-8"), written)
        self.assertEqual((opened["head"], opened["base"], opened["title"]), ("release/v2.2.0", "main", "Release 2.2.0"))
        self.assertEqual(changelog.parse_changelog(opened["body"]), (), "the release pull request passes the check")
        self.assertIn("https://github.com/", result.stderr)

    def test_open_pr_writes_nothing_when_a_body_is_invalid(self):
        git(self.repo, "commit", "-q", "--allow-empty", "-m", "Merge pull request #304: skipped the check")
        pulls = pathlib.Path(self.tmp.name) / "pulls"
        pulls.mkdir()
        for path in (FIXTURES / "pulls").glob("*.json"):
            (pulls / path.name).write_text(path.read_text(encoding="utf-8"), encoding="utf-8")
        (pulls / "304.json").write_text(json.dumps({"number": 304, "body": "No section.", "merged_at": "2026-12-02T00:00:00Z",
                                                    "user": {"login": "maintainer-a"}, "author_association": "OWNER"}),
                                        encoding="utf-8")
        result = run_script(["release", "--version", "2.2.0", "--date", "2026-12-05", "--repo", REPO,
                             "--gh", str(self.gh), "--open-pr"],
                            env={"FAKE_PULLS_DIR": str(pulls), "FAKE_GH_CALLS": str(self.calls)}, cwd=self.repo)
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("no `## Changelog` section", result.stderr)
        self.assertNotIn("2.2.0", (self.repo / "CHANGELOG.md").read_text(encoding="utf-8"))
        self.assertFalse(any(" -X " in line for line in self.calls.read_text(encoding="utf-8").splitlines()))

    def test_previous_tag_ignores_a_tag_on_a_merged_branch(self):
        git(self.repo, "tag", "v1.1.0", "task/290")
        result = self.release()
        self.assertEqual(result.returncode, 0, result.stderr)
        calls = self.calls.read_text(encoding="utf-8").splitlines()
        self.assertEqual(sorted(calls), [f"api repos/{REPO}/pulls/{n}" for n in (301, 302, 303)])

    def test_open_pr_reads_changelog_from_the_to_commit(self):
        target = git(self.repo, "rev-parse", "HEAD~1").strip()
        (self.repo / "CHANGELOG.md").write_text(
            "# Changelog\n\n## Unreleased\n\nSee pull request bodies.\n\n- Dirty working tree entry.\n\n"
            "## 1.0.0 - 2026-11-01\n\n### Added\n\n- The start.\n", encoding="utf-8")
        result = self.release("--to", target, "--open-pr")
        self.assertEqual(result.returncode, 0, result.stderr)
        commit = json.loads(pathlib.Path(f"{self.calls}.4.json").read_text(encoding="utf-8"))
        published = base64.b64decode(commit["content"]).decode("utf-8")
        self.assertNotIn("Dirty working tree entry.", published)

    def test_open_pr_explains_when_the_release_branch_already_exists(self):
        result = run_script(["release", "--version", "2.2.0", "--date", "2026-12-05", "--repo", REPO,
                             "--gh", str(self.gh), "--open-pr"],
                            env={"FAKE_PULLS_DIR": str(FIXTURES / "pulls"), "FAKE_GH_CALLS": str(self.calls),
                                 "FAKE_GH_REF_EXISTS": "1"}, cwd=self.repo)
        self.assertEqual(result.returncode, 3, result.stderr)
        self.assertIn("release/v2.2.0", result.stderr)
        self.assertIn("delete the branch before re-running", result.stderr)
        calls = self.calls.read_text(encoding="utf-8").splitlines()
        self.assertEqual(calls[3:], [f"api -X POST repos/{REPO}/git/refs --input -"])

    def test_an_explicit_range_limits_the_pull_requests(self):
        result = self.release("--from", "HEAD~1")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.calls.read_text(encoding="utf-8").splitlines(), [f"api repos/{REPO}/pulls/303"])

    def test_default_repository_targets_taskalisk_taskalisk(self):
        gh = pathlib.Path(self.tmp.name) / "gh-canonical"
        gh.write_text(FAKE_GH.replace("OWNER_REPO", "taskalisk/taskalisk"), encoding="utf-8")
        gh.chmod(0o755)
        result = run_script(["release", "--version", "2.2.0", "--date", "2026-12-05", "--from", "HEAD~1",
                             "--gh", str(gh)],
                            env={"FAKE_PULLS_DIR": str(FIXTURES / "pulls"), "FAKE_GH_CALLS": str(self.calls)},
                            cwd=self.repo)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.calls.read_text(encoding="utf-8").splitlines(),
                         ["api repos/taskalisk/taskalisk/pulls/303"])


class ReleaseCutOver(unittest.TestCase):
    """The first generated release: pull requests merged before the Changelog check existed are not read, and the
    hand-written Unreleased entries move into the release section."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        tmp = pathlib.Path(self.tmp.name)
        self.repo = tmp / "repo"
        self.repo.mkdir()
        self.calls = tmp / "calls.log"
        self.calls.write_text("", encoding="utf-8")
        self.gh = tmp / "gh"
        self.gh.write_text(FAKE_GH.replace("OWNER_REPO", REPO), encoding="utf-8")
        self.gh.chmod(0o755)
        r = self.repo
        git(r, "init", "-q", "-b", "main")
        (r / "CHANGELOG.md").write_text((FIXTURES / "cutover" / "CHANGELOG.before.md").read_text(encoding="utf-8"),
                                        encoding="utf-8")
        git(r, "add", "CHANGELOG.md")
        git(r, "commit", "-q", "-m", "Release 1.0.0")
        git(r, "tag", "v1.0.0")
        # Before the cut-over: no section in their bodies, and no fixture, so reading one fails the test. Their
        # titles come from the three message formats: GitHub's default merge, this repository's, and a squash.
        git(r, "commit", "-q", "--allow-empty", "-m", "Merge pull request #400 from someone/old-branch",
            "-m", "A default-format merge")
        git(r, "commit", "-q", "--allow-empty", "-m", "Merge pull request #401: an old change")
        git(r, "commit", "-q", "--allow-empty", "-m", "Another old change (#402)")
        # The cut-over: this merge adds the check, so it and every later pull request carry a section.
        add_check(r)
        git(r, "commit", "-q", "-m", "Merge pull request #301: list the widgets of a plan")
        git(r, "commit", "-q", "--allow-empty", "-m", "Fix the install command in the README (#302)")
        git(r, "commit", "-q", "--allow-empty", "-m", "Merge pull request #303: rename an internal module")

    def release(self, *extra):
        return run_script(["release", "--version", "2.2.0", "--date", "2026-12-05", "--repo", REPO,
                           "--gh", str(self.gh)] + list(extra),
                          env={"FAKE_PULLS_DIR": str(FIXTURES / "pulls"), "FAKE_GH_CALLS": str(self.calls)},
                          cwd=self.repo)

    def test_pull_requests_before_the_check_are_not_read_or_required(self):
        result = self.release()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(sorted(self.calls.read_text(encoding="utf-8").splitlines()),
                         [f"api repos/{REPO}/pulls/{n}" for n in (301, 302, 303)])
        self.assertIn("6 pull requests merged in v1.0.0..HEAD: 3 read, 3 merged before", result.stderr)

    def test_write_moves_the_hand_written_entries_into_the_release(self):
        # Oracle: change detection; CHANGELOG.after.md was written by hand from CHANGELOG.before.md, the three
        # fixture bodies and the documented order (hand-written entries first, then generated ones).
        result = self.release("--write")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.repo / "CHANGELOG.md").read_text(encoding="utf-8"),
                         (FIXTURES / "cutover" / "CHANGELOG.after.md").read_text(encoding="utf-8"))

    def test_stdout_is_the_section_that_write_inserts(self):
        result = self.release()
        after = (FIXTURES / "cutover" / "CHANGELOG.after.md").read_text(encoding="utf-8")
        section = after[after.index("## 2.2.0"):after.index("## 1.0.0")]
        self.assertEqual(result.stdout + "\n", section)

    def test_an_unknown_unreleased_subsection_is_refused(self):
        path = self.repo / "CHANGELOG.md"
        before = path.read_text(encoding="utf-8").replace("### Fixed", "### Removed")
        path.write_text(before, encoding="utf-8")
        result = self.release("--write")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("`### Removed`", result.stderr)
        self.assertEqual(path.read_text(encoding="utf-8"), before)

    def test_a_pull_request_after_the_cut_over_still_needs_a_section(self):
        git(self.repo, "commit", "-q", "--allow-empty", "-m", "Merge pull request #304: skipped the check")
        pulls = pathlib.Path(self.tmp.name) / "pulls"
        pulls.mkdir()
        for path in (FIXTURES / "pulls").glob("*.json"):
            (pulls / path.name).write_text(path.read_text(encoding="utf-8"), encoding="utf-8")
        (pulls / "304.json").write_text(json.dumps({"number": 304, "body": "No section.", "merged_at": "2026-12-02T00:00:00Z",
                                                    "user": {"login": "maintainer-a"}, "author_association": "OWNER"}),
                                        encoding="utf-8")
        result = run_script(["release", "--version", "2.2.0", "--date", "2026-12-05", "--repo", REPO,
                             "--gh", str(self.gh), "--write"],
                            env={"FAKE_PULLS_DIR": str(pulls), "FAKE_GH_CALLS": str(self.calls)}, cwd=self.repo)
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn(f"{REPO}#304", result.stderr)
        self.assertIn("no `## Changelog` section", result.stderr)
        self.assertEqual((self.repo / "CHANGELOG.md").read_text(encoding="utf-8"),
                         (FIXTURES / "cutover" / "CHANGELOG.before.md").read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()
