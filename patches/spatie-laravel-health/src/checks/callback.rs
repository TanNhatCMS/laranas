use crate::{Check, CheckResult, Context, Result};

pub struct CallbackCheck<F> {
    name: &'static str,
    callback: F,
}

impl<F> CallbackCheck<F> {
    pub fn new(name: &'static str, callback: F) -> Self {
        Self { name, callback }
    }
}

impl<F> Check for CallbackCheck<F>
where
    F: Fn(&Context<'_>) -> Result<CheckResult> + Send + Sync,
{
    fn default_name(&self) -> &'static str {
        self.name
    }
    fn run(&self, context: &Context<'_>) -> Result<CheckResult> {
        (self.callback)(context)
    }
}
