//! Role identity is domain data, not a permission grant. Trusted application
//! authorization resolves project policy and issues scoped attempt grants.
//!
//! The S0 caller-supplied `Policy::decide` API was deliberately removed: keeping
//! it beside the authoritative authorization service would create two policy
//! paths with different trust and isolation assumptions. Delivery-action policy
//! and approval consumption are introduced with their executable broker use case.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    Planner,
    Builder,
    Evaluator,
    ReleaseManager,
}
