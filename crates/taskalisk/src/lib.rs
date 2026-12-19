//! Taskalisk: the adapters that turn a plan computed by `issue-dag-core`
//! into what the Taskalisk skill reads, and the command line that plans a
//! live backlog.
//!
//! [`render`] writes the JSON result lines of a plan and performs no I/O;
//! [`views`] renders the ROADMAP block and the Mermaid flowcharts from the
//! same plan, also without I/O. [`cli`] is the `taskalisk` binary's `plan` command
//! (flyingrobots/taskalisk#31): it reads through the `gh` and `git` adapters,
//! plans with the core, and writes the rendered lines under the Parley
//! envelope ([`parley`]) with a receipt. Its `edit` command adds or removes one
//! edge in a child issue's `.blocked_by`, checked before its one write
//! (flyingrobots/taskalisk#1). [`artifacts`] projects an `ok` plan into the
//! graph `dag.json` and renders `dag.md`, `dag.dot` and the viewer `dag.html`
//! from it, which `plan` writes beside its receipt (flyingrobots/taskalisk#234,
//! flyingrobots/taskalisk#236).

mod admit;
mod aliases;
pub mod artifacts;
mod audit;
mod axio_shadow;
mod budget_plan;
pub mod claim_authority;
pub mod claim_journal;
pub mod claim_watch;
pub mod cli;
mod compare;
#[cfg(unix)]
pub mod coordinator;
mod create;
mod doctor;
mod edit;
mod explain;
mod gate;
pub mod git_locks_reservations;
mod human;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod lifecycle;
pub mod mission;
mod neighborhood;
mod not_found;
mod parked;
pub mod parley;
mod preflight;
#[cfg(target_os = "macos")]
mod progress;
mod published_scope;
#[cfg(unix)]
pub mod publisher;
pub mod render;
mod replay;
mod repository_moves;
mod review_audit;
mod rfc;
pub mod runner;
mod sha256;
mod task_body;
pub mod task_lease;
pub mod view_comments;
pub mod views;
mod views_command;
mod views_enroll;
pub mod views_ledger;
mod views_publish;
