
use super::relevance_scorer::RankingError;

#[derive(Debug, Clone, PartialEq)]
pub struct RankingSettings {
    pub title: f64,
    pub description: f64,
    pub body: f64,
    pub url: f64,
    pub accent_insensitive: bool,
    pub accent_discount: f64,
    pub debug: bool,
}

impl Default for RankingSettings {
    fn default() -> Self {
        Self {
            title: 0.60,
            description: 0.20,
            body: 0.15,
            url: 0.05,
            accent_insensitive: true,
            accent_discount: 0.50,
            debug: false,
        }
    }
}

impl RankingSettings {
    pub fn validate(&self) -> Result<(), RankingError> {
        let invalid = |message: &str| Err(RankingError::InvalidParameter(message.into()));
        let values = [self.title, self.description, self.body, self.url];
        if values.iter().any(|v| !v.is_finite() || *v < 0.0) {
            return invalid("Ranking weights/bonuses must be finite and nonnegative");
        }
        let sum = self.title + self.description + self.body + self.url;
        if !sum.is_finite() || sum <= 0.0 {
            return invalid("At least one field weight must be positive");
        }
        if !(0.0..1.0).contains(&self.accent_discount) {
            return invalid("Accent discount must be in [0,1)");
        }
        Ok(())
    }

    /// Title, description, body, url; normalised to sum 1. Call `validate` first.
    pub fn weights(&self) -> [f64; 4] {
        let sum = self.title + self.description + self.body + self.url;
        [
            self.title / sum,
            self.description / sum,
            self.body / sum,
            self.url / sum,
        ]
    }
}
