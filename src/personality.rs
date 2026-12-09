//! Rule-based personality: archetypes scored from computed traits. Pure and
//! deterministic, so the same JSON always yields the same personality.

use serde::Serialize;

/// Traits derived in `stats::compute`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Traits {
    /// Share of prompts sent 22:00 to 04:59 (0..1).
    pub night_share: f64,
    /// Share of sessions that are delegated children (0..1).
    pub child_share: f64,
    /// Kanban cards created in the year.
    pub kanban_created: u64,
    /// Distinct Hermes profiles with sessions.
    pub profiles_used: u64,
    /// Share of counted tool calls that write or edit files (0..1).
    pub build_share: f64,
    /// Share of counted tool calls that read, search or browse (0..1).
    pub research_share: f64,
    pub distinct_models: u64,
    pub longest_streak: u64,
    pub avg_hours_per_active_day: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Archetype {
    pub key: &'static str,
    pub name: &'static str,
    pub tagline: &'static str,
    /// 0..100, how strongly the traits match this archetype.
    pub score: u32,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Personality {
    pub primary: Archetype,
    /// Up to two further archetypes that scored at least 40.
    pub secondary: Vec<Archetype>,
    pub traits: TraitsOut,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TraitsOut {
    pub night_share: f64,
    pub child_share: f64,
    pub kanban_created: u64,
    pub profiles_used: u64,
    pub build_share: f64,
    pub research_share: f64,
    pub distinct_models: u64,
    pub longest_streak: u64,
    pub avg_hours_per_active_day: f64,
}

/// Linear ramp: 0 at `lo`, 100 at `hi` and above.
fn ramp(v: f64, lo: f64, hi: f64) -> u32 {
    if hi <= lo {
        return 0;
    }
    (((v - lo) / (hi - lo)).clamp(0.0, 1.0) * 100.0).round() as u32
}

fn r3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// Score every archetype. Thresholds:
/// - Orchestrator: kanban cards created (10 to 300) and profiles used (2 to 8), averaged.
/// - Delegator: child-session share 10% to 60%.
/// - Builder: write/edit share of tool calls 5% to 25%.
/// - Explorer: read/search/browse share 20% to 50%, plus a bonus for 3 to 10 models.
/// - Night Owl: night prompt share 10% to 35%.
/// - Marathoner: longest streak 7 to 60 days and 2 to 8 hours per active day, averaged.
pub fn scores(t: &Traits) -> Vec<Archetype> {
    let orchestrator =
        (ramp(t.kanban_created as f64, 10.0, 300.0) + ramp(t.profiles_used as f64, 2.0, 8.0)) / 2;
    let explorer =
        (ramp(t.research_share, 0.20, 0.50) * 3 + ramp(t.distinct_models as f64, 3.0, 10.0)) / 4;
    let marathoner =
        (ramp(t.longest_streak as f64, 7.0, 60.0) + ramp(t.avg_hours_per_active_day, 2.0, 8.0)) / 2;
    vec![
        Archetype {
            key: "orchestrator",
            name: "The Orchestrator",
            tagline: "You run a board, not a chat.",
            score: orchestrator,
        },
        Archetype {
            key: "delegator",
            name: "The Delegator",
            tagline: "Why do it once when ten agents can do it at once.",
            score: ramp(t.child_share, 0.10, 0.60),
        },
        Archetype {
            key: "builder",
            name: "The Builder",
            tagline: "Files in, features out.",
            score: ramp(t.build_share, 0.05, 0.25),
        },
        Archetype {
            key: "explorer",
            name: "The Explorer",
            tagline: "Read everything, then decide.",
            score: explorer,
        },
        Archetype {
            key: "night_owl",
            name: "The Night Owl",
            tagline: "Best ideas arrive after midnight.",
            score: ramp(t.night_share, 0.10, 0.35),
        },
        Archetype {
            key: "marathoner",
            name: "The Marathoner",
            tagline: "Day after day, hour after hour.",
            score: marathoner,
        },
    ]
}

/// Pick the highest-scoring archetype (ties go to list order). With no
/// signal at all the result is "The Apprentice".
pub fn classify(t: &Traits) -> Personality {
    let mut all = scores(t);
    // Stable sort keeps list order on ties.
    all.sort_by_key(|a| std::cmp::Reverse(a.score));
    let primary = if all[0].score == 0 {
        Archetype {
            key: "apprentice",
            name: "The Apprentice",
            tagline: "Every wrapped starts somewhere.",
            score: 0,
        }
    } else {
        all[0].clone()
    };
    let secondary = all
        .iter()
        .skip(1)
        .filter(|a| a.score >= 40)
        .take(2)
        .cloned()
        .collect();
    Personality {
        primary,
        secondary,
        traits: TraitsOut {
            night_share: r3(t.night_share),
            child_share: r3(t.child_share),
            kanban_created: t.kanban_created,
            profiles_used: t.profiles_used,
            build_share: r3(t.build_share),
            research_share: r3(t.research_share),
            distinct_models: t.distinct_models,
            longest_streak: t.longest_streak,
            avg_hours_per_active_day: t.avg_hours_per_active_day,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_traits_are_apprentice() {
        let p = classify(&Traits::default());
        assert_eq!(p.primary.key, "apprentice");
        assert!(p.secondary.is_empty());
    }

    #[test]
    fn night_owl_wins_on_night_share() {
        let p = classify(&Traits {
            night_share: 0.5,
            ..Default::default()
        });
        assert_eq!(p.primary.key, "night_owl");
        assert_eq!(p.primary.score, 100);
    }

    #[test]
    fn delegator_and_orchestrator() {
        let p = classify(&Traits {
            child_share: 0.7,
            kanban_created: 300,
            profiles_used: 8,
            ..Default::default()
        });
        // Tie at 100: list order puts the Orchestrator first.
        assert_eq!(p.primary.key, "orchestrator");
        assert_eq!(p.secondary[0].key, "delegator");
    }

    #[test]
    fn ramp_bounds() {
        assert_eq!(ramp(0.0, 1.0, 2.0), 0);
        assert_eq!(ramp(1.5, 1.0, 2.0), 50);
        assert_eq!(ramp(9.0, 1.0, 2.0), 100);
    }
}
