//! hermes-wrapped: a year in review for a whole Hermes agent setup.
//!
//! The data layer is split into pluggable source readers (`sources`), a pure
//! aggregation step (`stats`) and a rule-based personality classifier
//! (`personality`). Every reader is strictly read-only.

pub mod context;
pub mod demo;
pub mod model;
pub mod personality;
pub mod public;
pub mod render;
pub mod sources;
pub mod stats;

use anyhow::Result;
use rayon::prelude::*;

use crate::context::Context;
use crate::model::{Collected, SourceNote};
use crate::sources::Reader;

/// Run every reader in parallel and merge the results. A failing reader is
/// turned into a "skipped" source note, never a hard error.
pub fn collect(ctx: &Context, readers: &[Box<dyn Reader>]) -> Collected {
    let parts: Vec<Collected> = readers
        .par_iter()
        .map(|r| match r.read(ctx) {
            Ok(c) => c,
            Err(e) => {
                let mut c = Collected::default();
                c.notes.push(SourceNote::skipped(
                    r.kind(),
                    &r.label(),
                    &ctx.display_path(&r.path()),
                    &format!("read failed: {e:#}"),
                ));
                c
            }
        })
        .collect();
    let mut all = Collected::default();
    for p in parts {
        all.merge(p);
    }
    all.notes
        .sort_by(|a, b| (&a.kind, &a.source).cmp(&(&b.kind, &b.source)));
    all
}

/// Convenience: collect and compute the final stats document.
pub fn build(ctx: &Context, readers: &[Box<dyn Reader>]) -> Result<stats::Wrapped> {
    let collected = collect(ctx, readers);
    Ok(stats::compute(ctx, collected))
}
