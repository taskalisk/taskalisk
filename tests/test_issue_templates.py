"""Structure and installation checks for the canonical issue templates."""
import pathlib
import re
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[1]
TEMPLATES = ROOT / "skills" / "taskalisk" / "templates" / "issue"
# The seven task types the frontmatter model defines (docs/frontmatter-model.md, `.type`).
TYPES = ["feature", "bug", "decision", "research", "investigation", "spike", "task"]
# The four containers the skill builds (skills/taskalisk/SKILL.md, Containers). The format has no key for
# which one an issue is: the template and the title carry it.
CONTAINERS = ["roadmap", "milestone", "release", "workstream"]
SELF = ("example-owner/example-repo", 7)


def filed_body(name):
    """The issue body GitHub stores: the template without its header, NEW replaced by the issue number."""
    text = (TEMPLATES / f"{name}.md").read_text(encoding="utf-8")
    match = re.match(r"---\n.*?\n---\n", text, re.S)
    if not match:
        raise AssertionError(f"{name}.md has no GitHub template header")
    return text[match.end():].lstrip("\n").replace("OWNER/REPO#NEW", f"{SELF[0]}#{SELF[1]}")


def template_names(folder):
    """The template files in a folder, by name. A hidden file (a `.DS_Store` the system writes, which
    git ignores) is not a template, and is neither installed nor drift."""
    return sorted(p.name for p in folder.iterdir() if p.is_file() and not p.name.startswith("."))


class IssueTemplatesTest(unittest.TestCase):
    def test_one_template_per_task_type_and_container(self):
        self.assertEqual(sorted(n[:-3] for n in template_names(TEMPLATES) if n.endswith(".md")),
                         sorted(TYPES + CONTAINERS))

    def test_templates_are_generic(self):
        # Deny by default: no project, owner, runtime or machine-local path may appear.
        forbidden = re.compile(r"(?i)parley|flyingrobots|\bbun\b|/" + "Users/|/" + "home/")
        files = [TEMPLATES / n for n in template_names(TEMPLATES)]
        self.assertEqual(len(files), len(TYPES) + len(CONTAINERS) + 1, "eleven templates and config.yml")
        for path in files:
            with self.subTest(file=path.name):
                self.assertIsNone(forbidden.search(path.read_text(encoding="utf-8")))

    def test_every_template_opens_with_the_writing_tasks_sections_in_order(self):
        # Oracle: the "Body sections" table of skills/taskalisk/WRITING-TASKS.md, read from the file.
        guide = (ROOT / "skills" / "taskalisk" / "WRITING-TASKS.md").read_text(encoding="utf-8")
        table = re.search(r"(?ms)^## Body sections\n(.*?)(?=^## )", guide).group(1)
        required = re.findall(r"(?m)^\| ([A-Z][^|]*?) \| ", table)[1:]  # drop the header row
        self.assertEqual(len(required), 6, f"WRITING-TASKS.md sections read: {required}")
        for name in TYPES:
            with self.subTest(template=name):
                headings = re.findall(r"(?m)^## (.+)$", filed_body(name))
                self.assertEqual(headings[:len(required)], required)

    def test_every_template_keeps_its_definition_of_done(self):
        for name in TYPES:
            with self.subTest(template=name):
                self.assertRegex(filed_body(name), r"(?m)^## Definition of Done$")


def frontmatter(body):
    """The keys of a filed body's first fenced yaml block, and the text after it."""
    match = re.match(r"```yaml\n(.*?)\n```\n", body, re.S)
    if not match:
        raise AssertionError("the body does not open with a yaml block")
    keys = dict(line.split(": ", 1) for line in match.group(1).splitlines())
    return keys, body[match.end():]


class ContainerTemplatesTest(unittest.TestCase):
    """The ROADMAP, milestone, release and workstream templates (flyingrobots/taskalisk#287). Whether a
    filled one is admitted as a container is checked by `crates/issue-dag-core/tests/templates.rs`."""

    def test_every_container_template_carries_container_frontmatter(self):
        for name in CONTAINERS:
            with self.subTest(template=name):
                keys, _ = frontmatter(filed_body(name))
                self.assertEqual(keys, {".dag": "issue-dag/2", ".id": f"{SELF[0]}#{SELF[1]}",
                                        ".kind": "container", ".children": "[]"})

    def test_every_container_template_opens_with_what_it_is_and_is_not(self):
        for name in CONTAINERS:
            with self.subTest(template=name):
                _, rest = frontmatter(filed_body(name))
                opening = rest.lstrip("\n").split("\n", 1)[0]
                article = "The ROADMAP " if name == "roadmap" else f"A {name} "
                self.assertTrue(opening.startswith(article), opening)
                self.assertRegex(opening, r"\b(is not|it never blocks)\b")

    def test_each_container_template_has_its_sections(self):
        expected = {
            "roadmap": ["Outcome", "Out of scope"],
            "milestone": ["Outcome", "Out of scope", "Done when"],
            "release": ["Outcome", "Scheduled by", "Version and targets", "Out of scope", "Done when"],
            "workstream": ["Purpose", "Out of scope"],
        }
        for name in CONTAINERS:
            with self.subTest(template=name):
                self.assertEqual(re.findall(r"(?m)^## (.+)$", filed_body(name)), expected[name])

    def test_a_release_says_it_is_not_a_milestone_or_a_workstream_and_may_sit_in_one(self):
        # flyingrobots/taskalisk#232, acceptance 3.
        _, rest = frontmatter(filed_body("release"))
        opening = rest.lstrip("\n").split("\n", 1)[0]
        self.assertIn("not a milestone and not a workstream", opening)
        self.assertIn("may be placed in a milestone", opening)


INSTALLED = ROOT / ".github" / "ISSUE_TEMPLATE"

THIS_REPO = ("taskalisk/taskalisk", 83)


class InstalledTemplatesTest(unittest.TestCase):
    """flyingrobots/taskalisk#83: this repository's issue forms are the canonical templates, installed with
    the guarded installer (OWNER/REPO replaced by this repository), and cannot drift from them."""

    def test_the_installed_folder_holds_exactly_the_canonical_files(self):
        self.assertTrue(INSTALLED.is_dir(), ".github/ISSUE_TEMPLATE/ is missing")
        self.assertEqual(template_names(INSTALLED), template_names(TEMPLATES))

    def test_every_listing_of_a_template_folder_skips_hidden_files(self):
        """Only template_names lists a folder, so no test reads a `.DS_Store` as a template."""
        source = pathlib.Path(__file__).read_text(encoding="utf-8").splitlines()
        listings = [n for n, line in enumerate(source, 1) if re.search(r"[\w)]\.(?:iterdir\(\)|glob\()", line)]
        inside = [n for n in listings if "if p.is_file() and not p.name.startswith(\".\")" in source[n - 1]]
        self.assertEqual(listings, inside, "list a template folder only through template_names")

    def test_a_hidden_file_left_by_the_system_is_not_drift(self):
        """A `.DS_Store` that macOS writes into either folder is not a template; it must not fail the suite."""
        import tempfile
        with tempfile.TemporaryDirectory() as tmp:
            folder = pathlib.Path(tmp)
            (folder / "task.md").write_text("x")
            (folder / ".DS_Store").write_bytes(b"\x00\x01")
            self.assertEqual(template_names(folder), ["task.md"])

    def test_each_installed_file_is_its_canonical_template_for_this_repository(self):
        for name in template_names(TEMPLATES):
            canonical = TEMPLATES / name
            with self.subTest(canonical.name):
                installed = INSTALLED / canonical.name
                self.assertTrue(installed.is_file(), f"{canonical.name} is not installed")
                expected = canonical.read_text(encoding="utf-8").replace("OWNER/REPO#NEW", f"{THIS_REPO[0]}#NEW")
                self.assertEqual(installed.read_text(encoding="utf-8"), expected,
                                 f"{canonical.name} differs from its canonical template; reinstall it with the guarded installer")

if __name__ == "__main__":
    unittest.main()
