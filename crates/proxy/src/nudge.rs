//! Billion-context nudge gate (ticket 20). The state machine is pure: no clock, no IO.
//! `load` and `save` are the only IO, for the Session's `nudge.json`.
//!
//! The first nudge fires when context tokens reach `max(min(75000, window / 2), window / 10)`
//! and the Session has compressible mass. Pressure fires every turn while usage is at or over
//! `maxContextLimit`, emergency over `emergencyThresholdPercent`; both win over the first
//! nudge and need compressible mass of at least `minPressureBenefitTokens` (default
//! `max(5000, window / 100)`). After a nudge, another fires as soon as the context has
//! grown by `NUDGE_GROWTH_TOKENS` since the previous one, so a model that skipped one
//! nudge is asked again. Tier 3 fires once at its block count under the pressure band; tier 2
//! fires when block summaries outweigh the raw turns. A successful compress keeps the gate
//! shut, so the next fold waits for that same growth step: a fold rewrites the provider
//! cache from its first turn on, and folding on every step keeps the cache cold.
//!
//! Bands and minimums follow the reference (billion-context, `maxContextLimit` 75%,
//! `emergencyThresholdPercent` 95%, `minCompressRange` 5000, `nudgeGrowthTokens`
//! 50000). The first nudge's threshold is this project's own (ticket 20): it follows the
//! window, because a fold restarts the provider cache, so folding a large window early buys
//! little and costs a full-price request.

use serde::{Deserialize, Serialize};
use std::path::Path;

/// Tokens at which the first nudge fires for any window of 150000 or more.
pub const FIRST_NUDGE_TOKENS: u64 = 75_000;
/// Smallest compressible mass that can carry a nudge (reference `minCompressRange`).
pub const MIN_COMPRESS_RANGE: u64 = 5_000;
/// Context growth that earns another nudge while nothing is folded (reference
/// `nudgeGrowthTokens`).
pub const NUDGE_GROWTH_TOKENS: u64 = 50_000;
/// Growth that repeats a nudge the agent has not answered with a compress yet.
pub const RENUDGE_GROWTH_TOKENS: u64 = 15_000;

/// Rounds in a row a band nudge waits on an estimate reading (reference `maxEstimateHoldRounds`).
pub const MAX_ESTIMATE_HOLD_ROUNDS: u64 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NudgeConfig {
    pub max_context_limit_pct: u64,
    pub emergency_threshold_pct: u64,
    /// 0 means `max(MIN_COMPRESS_RANGE, window / 100)`.
    pub min_pressure_benefit_tokens: u64,
    pub tier2_trigger: u64,
    pub tier3_trigger: u64,
    pub estimate: bool,
}

impl Default for NudgeConfig {
    fn default() -> Self {
        Self {
            max_context_limit_pct: 75,
            emergency_threshold_pct: 95,
            min_pressure_benefit_tokens: 0,
            tier2_trigger: 1_000,
            tier3_trigger: 2_000,
            estimate: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NudgeKind {
    First,
    Pressure,
    Emergency,
    Tier2,
    Tier3,
}

impl NudgeKind {
    /// Event and prompt suffix, e.g. `tier2` or `first`.
    pub fn name(self) -> &'static str {
        match self {
            Self::First => "first",
            Self::Pressure => "pressure",
            Self::Emergency => "emergency",
            Self::Tier2 => "tier2",
            Self::Tier3 => "tier3",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Nudge {
    pub kind: NudgeKind,
    pub over_limit: bool,
    pub emergency: bool,
    pub since_last: u64,
}
/// Per-Session nudge state. `first_fired` is the gate: it is open after the first
/// nudge and closed again by a compress.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NudgeState {
    first_fired: bool,
    #[serde(default)]
    last_nudge_tokens: u64,
    /// A nudge fired and no compress followed; cleared by `reset_after_compress`.
    #[serde(default)]
    pending: bool,
    #[serde(default)]
    tier2_fired: bool,
    #[serde(default)]
    tier3_fired: bool,
    #[serde(default)]
    estimate_streak: u64,
    #[serde(default)]
    distilling: bool,
}

impl NudgeState {
    /// Decides whether a nudge is due with the default bands and no blocks.
    pub fn observe(&mut self, tokens: u64, window: u64, compressible: u64) -> Option<Nudge> {
        self.observe_with(tokens, window, compressible, 0, &NudgeConfig::default())
    }

    pub fn distilling(&self) -> bool {
        self.distilling
    }

    pub fn observe_with(
        &mut self,
        tokens: u64,
        window: u64,
        compressible: u64,
        active_blocks: u64,
        config: &NudgeConfig,
    ) -> Option<Nudge> {
        self.observe_summaries(tokens, window, (compressible, 0), active_blocks, config)
    }

    /// Decides whether a nudge is due for this turn. `tokens` is the context size the
    /// model will see, `window` the model's context window, `mass` the token mass the model
    /// could still fold as `(raw turns, adjacent block summaries)`, `active_blocks` the stored folds.
    pub fn observe_summaries(
        &mut self,
        tokens: u64,
        window: u64,
        (compressible, summaries): (u64, u64),
        active_blocks: u64,
        config: &NudgeConfig,
    ) -> Option<Nudge> {
        if window == 0 {
            return None;
        }
        // Growth is measured from the last nudge or the lowest count since, so a context
        // that shrank earns its next nudge from its new size.
        self.last_nudge_tokens = self.last_nudge_tokens.min(tokens);
        let over_limit = at_percent(tokens, window, config.max_context_limit_pct);
        let emergency = at_percent(tokens, window, config.emergency_threshold_pct);
        let floor = pressure_floor(window, config.min_pressure_benefit_tokens);
        // Usage over a band wins over the gentle first nudge, so a Session already at
        // 97 percent after a compress gets the emergency, not the first.
        if config.estimate {
            if (emergency || over_limit)
                && compressible >= floor
                && self.estimate_streak < MAX_ESTIMATE_HOLD_ROUNDS
            {
                self.estimate_streak += 1;
                return None;
            }
        } else {
            self.estimate_streak = 0;
        }
        let grown = tokens.saturating_sub(self.last_nudge_tokens)
            >= if self.pending {
                RENUDGE_GROWTH_TOKENS
            } else {
                NUDGE_GROWTH_TOKENS
            };
        let kind = if emergency && compressible >= floor {
            NudgeKind::Emergency
        } else if over_limit && compressible >= floor {
            NudgeKind::Pressure
        } else if summaries >= FIRST_NUDGE_TOKENS && summaries > compressible && grown {
            NudgeKind::Tier2
        } else if !self.first_fired {
            if compressible < MIN_COMPRESS_RANGE || tokens < first_threshold(window) {
                return None;
            }
            NudgeKind::First
        } else if compressible >= floor && grown {
            NudgeKind::First
        } else if compressible >= floor
            && active_blocks >= config.tier3_trigger
            && !self.tier3_fired
        {
            self.tier3_fired = true;
            NudgeKind::Tier3
        } else if compressible >= floor
            && active_blocks >= config.tier2_trigger
            && !self.tier2_fired
        {
            self.tier2_fired = true;
            NudgeKind::Tier2
        } else {
            return None;
        };
        let since_last = tokens.saturating_sub(self.last_nudge_tokens);
        self.first_fired = true;
        self.pending = true;
        self.distilling = kind == NudgeKind::Tier2;
        self.last_nudge_tokens = tokens;
        Some(Nudge {
            kind,
            over_limit,
            emergency,
            since_last,
        })
    }

    /// A successful compress ends the sticky emergency truncation, and clears the tier flags
    /// without reopening the first-nudge gate: the context the fold left is not new, so the
    /// next fold waits for `NUDGE_GROWTH_TOKENS` since the last nudge, the same growth step a
    /// nudge leaves behind. Otherwise every step over the threshold would fold again and
    /// restart the provider cache from turn 1.
    pub fn reset_after_compress(&mut self) {
        self.pending = false;
        self.tier2_fired = false;
        self.tier3_fired = false;
        self.distilling = false;
    }
}

/// `max(min(FIRST_NUDGE_TOKENS, window / 2), window / 10)`, computed in integers. A large window
/// keeps the first fold proportional to its capacity: a recorded 1M-window Session sat at 124k
/// tokens with 97% cache hits, so folding it at 75k only restarted the provider cache.
fn first_threshold(window: u64) -> u64 {
    FIRST_NUDGE_TOKENS.min(window / 2).max(window / 10)
}

/// `max(MIN_COMPRESS_RANGE, window / 100)` unless Settings pins a value.
fn pressure_floor(window: u64, configured: u64) -> u64 {
    if configured > 0 {
        configured
    } else {
        MIN_COMPRESS_RANGE.max(window / 100)
    }
}

fn at_percent(tokens: u64, window: u64, percent: u64) -> bool {
    u128::from(tokens) * 100 >= u128::from(window) * u128::from(percent)
}

/// Loads the Session nudge state. A missing or unreadable file means no nudge yet.
pub fn load(path: &Path) -> NudgeState {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Writes the state to a temp file next to `path`, then renames it over `path`, so a
/// crash never leaves a half-written file.
pub fn save(path: &Path, state: &NudgeState) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string(state).map_err(std::io::Error::other)?;
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimate_reading_holds_band_nudge_then_fires() {
        let config = NudgeConfig {
            estimate: true,
            ..NudgeConfig::default()
        };
        let mut state = NudgeState::default();
        for _ in 0..MAX_ESTIMATE_HOLD_ROUNDS {
            assert!(state
                .observe_with(160_000, 200_000, 100_000, 0, &config)
                .is_none());
        }
        let nudge = state
            .observe_with(160_000, 200_000, 100_000, 0, &config)
            .unwrap();
        assert_eq!(nudge.kind, NudgeKind::Pressure);
        let billed = NudgeConfig::default();
        assert!(NudgeState::default()
            .observe_with(160_000, 200_000, 100_000, 0, &billed)
            .is_some());
    }

    #[test]
    fn unanswered_nudge_repeats_sooner_than_a_compressed_one() {
        let config = NudgeConfig::default();
        let mut state = NudgeState::default();
        let w = 1_000_000;
        assert!(state.observe_with(100_000, w, 90_000, 0, &config).is_some());
        assert!(state.observe_with(110_000, w, 90_000, 0, &config).is_none());
        assert!(state.observe_with(115_000, w, 90_000, 0, &config).is_some());
        state.reset_after_compress();
        assert!(state.observe_with(131_000, w, 90_000, 0, &config).is_none());
        assert!(state.observe_with(165_000, w, 90_000, 0, &config).is_some());
    }
    #[test]
    fn block_summaries_heavier_than_the_raw_turns_fire_tier2_until_a_compress() {
        let config = NudgeConfig::default();
        let w = 1_000_000;
        let tier = |state: &mut NudgeState, tokens, raw, summaries| {
            state
                .observe_summaries(tokens, w, (raw, summaries), 3, &config)
                .map(|nudge| nudge.kind)
        };
        let mut raw_heavy = NudgeState::default();
        assert_eq!(
            tier(&mut raw_heavy, 160_000, 80_000, 80_000),
            Some(NudgeKind::First)
        );
        let mut state = NudgeState::default();
        assert_eq!(
            tier(&mut state, 160_000, 6_000, 80_000),
            Some(NudgeKind::Tier2)
        );
        assert!(state.distilling());
        assert_eq!(tier(&mut state, 170_000, 6_000, 80_000), None);
        assert_eq!(
            tier(&mut state, 176_000, 6_000, 80_000),
            Some(NudgeKind::Tier2)
        );
        state.reset_after_compress();
        assert!(!state.distilling());
        assert_eq!(tier(&mut state, 200_000, 6_000, 80_000), None);
        assert_eq!(
            tier(&mut state, 230_000, 6_000, 80_000),
            Some(NudgeKind::Tier2)
        );
    }
}
