//! Events dispatched for each executed check, including checks that crash.
use crate::CheckResult;

#[derive(Debug, Clone)]
pub struct CheckStarting {
    pub name: String,
    pub label: String,
}

#[derive(Debug, Clone)]
pub struct CheckEnded {
    pub result: CheckResult,
}
