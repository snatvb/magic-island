use super::link::Resolution;
use super::{PriceTable, Resolved, Speed, TokenUsage};

#[derive(Clone, Copy)]
pub struct ModelPricing<'a> {
    resolution: Resolution<'a>,
}

#[derive(Clone, Copy)]
pub struct BuiltinPricing<'a> {
    resolved: Resolved<'a>,
}

impl BuiltinPricing<'_> {
    pub fn cost_as(&self, tokens: &TokenUsage, speed: Speed, long_context: bool) -> Option<f64> {
        Resolution {
            resolved: self.resolved,
            linked: false,
        }
        .cost(tokens, speed, long_context)
    }
}

impl ModelPricing<'_> {
    pub fn cost_usd(&self, usage: &TokenUsage, speed: Speed) -> Option<f64> {
        self.resolution.cost_for(usage, speed)
    }

    pub fn cost_as(&self, tokens: &TokenUsage, speed: Speed, long_context: bool) -> Option<f64> {
        self.resolution.cost(tokens, speed, long_context)
    }

    pub fn long_context(&self, usage: &TokenUsage) -> bool {
        self.resolution.long_context(usage)
    }

    pub fn cost_with_report(
        &self,
        usage: &TokenUsage,
        speed: Speed,
        reported: Option<f64>,
    ) -> Option<f64> {
        if self.resolution.chosen_by_user() {
            return self.cost_usd(usage, speed);
        }
        match reported {
            Some(reported) if reported > 0.0 => Some(reported),
            _ => self.cost_usd(usage, speed),
        }
    }

    pub fn cost_of_row(
        &self,
        tokens: &TokenUsage,
        unreported: &TokenUsage,
        speed: Speed,
        long_context: bool,
        reported_usd: f64,
    ) -> f64 {
        if self.resolution.chosen_by_user() {
            return self
                .cost_as(tokens, speed, long_context)
                .unwrap_or_default();
        }
        reported_usd
            + self
                .cost_as(unreported, speed, long_context)
                .unwrap_or_default()
    }
}

impl PriceTable {
    pub fn model_pricing(&self, model_id: &str) -> ModelPricing<'_> {
        ModelPricing {
            resolution: self.resolve(model_id),
        }
    }

    pub fn builtin_model_pricing(&self, model_id: &str) -> BuiltinPricing<'_> {
        BuiltinPricing {
            resolved: self.resolve_table(model_id),
        }
    }
}
