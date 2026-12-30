//! Modular rule plugin boundary for `taskalisk/capability-audit/1`
//! (`taskalisk/taskalisk#667` and Wave 3 `#698`–`#702`).
//!
//! Each capability-audit rule family implements [`CapabilityAuditRule`] in its
//! own module and registers in [`default_rules`] (or is passed directly to
//! [`super::audit_backlog_capabilities_with_rules`]).

pub mod capability;

use super::{CapabilityAuditContext, CapabilityFinding};

pub use capability::{
    CORE_CAPABILITY_RULE, CoreCapabilityRule, RULE_CAP_CONFLICT, RULE_CAP_INSUFFICIENT,
    RULE_CAP_MISSING_EDGE, RULE_CAP_NO_PROVIDER, RULE_CAP_SATISFIED,
};

/// Deterministic, side-effect-free backlog capability audit rule.
pub trait CapabilityAuditRule: Send + Sync {
    /// Stable rule-family identifier (for example `"capability"`, `"workflow"`, `"interface"`).
    fn rule_family(&self) -> &'static str;

    /// Evaluate the rule over `ctx`, appending any findings to `out`.
    ///
    /// Implementations must use `ctx.try_consume_comparison()` for pairwise
    /// candidate checks and must never perform I/O, consult ambient clocks, or
    /// mutate recorded graph edges.
    fn evaluate(&self, ctx: &CapabilityAuditContext<'_>, out: &mut Vec<CapabilityFinding>);
}

/// Default versioned rule registry for `taskalisk/capability-audit/1`.
///
/// Downstream Wave 3 rules (`workflow`, `interface`, `behavior`, `structure`,
/// `verification`) register here in deterministic order.
#[must_use]
pub fn default_rules() -> Vec<&'static dyn CapabilityAuditRule> {
    vec![&CORE_CAPABILITY_RULE]
}
