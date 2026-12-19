use super::{Field, Issues, Provider, Quality, Tokens, object};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(super) struct Usage {
    pub tokens: Tokens,
    pub original_total: Option<i64>,
    pub quality: Quality,
}

#[derive(Deserialize)]
struct Counts {
    input_tokens: Option<i64>,
    output_tokens: Option<i64>,
    total_tokens: Option<i64>,
    cached_input_tokens: Option<i64>,
    cache_write_input_tokens: Option<i64>,
    reasoning_output_tokens: Option<i64>,
    cache_read_input_tokens: Option<i64>,
    cache_creation_input_tokens: Option<i64>,
}

const COUNT_LIMIT: i64 = 1_000_000_000_000;

impl Usage {
    pub fn counter(raw: Field<'_>, issues: &mut Issues) -> Option<Self> {
        let counts = Self::decode(raw, issues)?;
        if counts.input_tokens.is_none() || counts.output_tokens.is_none() {
            issues.invalid_usage += 1;
            return None;
        }
        counts.normalize(Provider::Codex, issues)
    }

    pub fn read(provider: Provider, raw: Field<'_>, issues: &mut Issues) -> Option<Self> {
        Self::decode(raw, issues)?
            .normalize(provider, issues)
            .filter(|v| v.tokens.total() > 0)
    }

    fn decode(raw: Field<'_>, issues: &mut Issues) -> Option<Counts> {
        if raw.is_none() {
            issues.missing_usage += 1;
            return None;
        }
        let Some(counts) = object::<Counts>(raw) else {
            issues.invalid_usage += 1;
            return None;
        };
        Some(counts)
    }

    pub fn plus(self, increment: Self) -> Option<Self> {
        let a = self.tokens;
        let b = increment.tokens;
        let tokens = Tokens {
            input_uncached: a.input_uncached + b.input_uncached,
            cache_read: a.cache_read + b.cache_read,
            cache_write: a.cache_write + b.cache_write,
            output: a.output + b.output,
            reasoning: a.reasoning + b.reasoning,
        };
        (tokens.total() <= 2 * COUNT_LIMIT).then_some(Self {
            tokens,
            original_total: None,
            quality: Quality::Partial,
        })
    }
}

impl Counts {
    fn normalize(self, provider: Provider, issues: &mut Issues) -> Option<Usage> {
        let input = self.input_tokens;
        let output = self.output_tokens;
        let original_total = self.total_tokens;
        let (read, write, reasoning, missing) = match provider {
            Provider::Codex => (
                self.cached_input_tokens,
                self.cache_write_input_tokens,
                self.reasoning_output_tokens,
                self.cached_input_tokens.is_none() || self.reasoning_output_tokens.is_none(),
            ),
            Provider::ClaudeCode => (
                self.cache_read_input_tokens,
                self.cache_creation_input_tokens,
                None,
                self.cache_read_input_tokens.is_none()
                    || self.cache_creation_input_tokens.is_none(),
            ),
        };
        if [input, output, read, write, reasoning, original_total]
            .into_iter()
            .flatten()
            .any(|n| !(0..=COUNT_LIMIT).contains(&n))
        {
            issues.invalid_usage += 1;
            return None;
        }
        let cache_read = read.unwrap_or_default();
        let cache_write = write.unwrap_or_default();
        let mut input_uncached = input.unwrap_or_default();
        if provider == Provider::Codex {
            input_uncached -= cache_read + cache_write;
        }
        let tokens = Tokens {
            input_uncached,
            cache_read,
            cache_write,
            output: output.unwrap_or_default(),
            reasoning: reasoning.unwrap_or_default(),
        };
        if input_uncached < 0 || tokens.reasoning > tokens.output {
            issues.invalid_usage += 1;
            return None;
        }
        if tokens.total() == 0 && original_total != Some(0) {
            if input.is_none() && output.is_none() && original_total.is_none() {
                issues.missing_usage += 1;
            }
            return None;
        }
        let quality = if original_total.is_some_and(|reported| reported != tokens.total()) {
            issues.invalid_usage += 1;
            Quality::Partial
        } else if missing || input.is_none() || output.is_none() {
            Quality::Partial
        } else if original_total.is_some() {
            Quality::Confirmed
        } else {
            Quality::Derived
        };
        Some(Usage {
            tokens,
            original_total,
            quality,
        })
    }
}
