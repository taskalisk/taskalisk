//! The normal frontmatter admission path accepts all filed task and container forms.

use std::fs;
use std::path::Path;

use issue_dag_core::{IssueRef, Judgement, Kind, Repo, TaskDraft, TaskType, admit};

const TASK_TYPES: [&str; 7] = [
    "bug",
    "decision",
    "feature",
    "investigation",
    "research",
    "spike",
    "task",
];

/// The container forms the skill builds (flyingrobots/taskalisk#287). The
/// format has no key for which one an issue is: the template carries it.
const CONTAINERS: [&str; 4] = ["milestone", "release", "roadmap", "workstream"];

const FOLDERS: [(&str, &str, &str); 2] = [
    (
        "skills/taskalisk/templates/issue",
        "OWNER/REPO#NEW",
        "example-owner/example-repo#7",
    ),
    (
        ".github/ISSUE_TEMPLATE",
        "taskalisk/taskalisk#NEW",
        "taskalisk/taskalisk#83",
    ),
];

fn template(folder: &str, name: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let text = fs::read_to_string(root.join(folder).join(format!("{name}.md"))).expect("task form");
    let (_, body) = text
        .strip_prefix("---\n")
        .and_then(|text| text.split_once("\n---\n"))
        .expect("GitHub template header");
    body.to_owned()
}

#[test]
fn filed_templates_are_valid_tasks_of_the_expected_type() {
    for (folder, placeholder, address) in FOLDERS {
        let id = IssueRef::parse(address).expect("fixture address");
        for name in TASK_TYPES {
            let body = template(folder, name).replace(placeholder, address);
            let Judgement::Valid { record, .. } = admit(&body, Some(&id)) else {
                panic!("{folder}/{name} is not accepted as a task");
            };
            assert_eq!(record.kind, Kind::Task, "{folder}/{name}");
            assert_eq!(record.task_type, TaskType::parse(name), "{folder}/{name}");
        }
    }
}

#[test]
fn filed_container_templates_are_valid_containers_without_a_type() {
    for (folder, placeholder, address) in FOLDERS {
        let id = IssueRef::parse(address).expect("fixture address");
        for name in CONTAINERS {
            let body = template(folder, name).replace(placeholder, address);
            let Judgement::Valid { record, .. } = admit(&body, Some(&id)) else {
                panic!("{folder}/{name} is not accepted as a container");
            };
            assert_eq!(record.kind, Kind::Container, "{folder}/{name}");
            assert_eq!(record.task_type, None, "{folder}/{name}");
            assert_eq!(record.blocked_by, None, "{folder}/{name}");
            assert_eq!(record.children, Some(Vec::new()), "{folder}/{name}");
        }
    }
}

#[test]
fn an_unfilled_container_template_is_rejected() {
    let id = IssueRef::parse("example-owner/example-repo#7").expect("fixture address");
    for name in CONTAINERS {
        let body = template("skills/taskalisk/templates/issue", name);
        assert!(
            matches!(admit(&body, Some(&id)), Judgement::Invalid(_)),
            "{name}"
        );
    }
}

/// `taskalisk create` files tasks only, so the skill files a container with
/// the forge's own issue form and sets `.id` afterwards
/// (`skills/taskalisk/SKILL.md`, Containers). A container draft, its `.id`
/// line left out as `create` requires, is refused for its kind.
#[test]
fn create_refuses_a_container_draft() {
    let repo = Repo::parse("example-owner/example-repo").expect("fixture repository");
    for name in CONTAINERS {
        let draft =
            template("skills/taskalisk/templates/issue", name).replace(".id: OWNER/REPO#NEW\n", "");
        assert!(!draft.contains(".id:"), "{name} keeps an .id line");
        let Err(reason) = TaskDraft::new(&repo, "Milestone: ship it", &draft) else {
            panic!("{name} was accepted as a task draft");
        };
        assert_eq!(reason, "the draft must have .kind: task", "{name}");
    }
}

#[test]
fn an_unfilled_template_is_rejected() {
    let body = template("skills/taskalisk/templates/issue", "feature");
    let id = IssueRef::parse("example-owner/example-repo#7").expect("fixture address");
    assert!(matches!(admit(&body, Some(&id)), Judgement::Invalid(_)));
}
