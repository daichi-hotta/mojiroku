//! Fetch the production tiers with the same pinned URLs and checksums as the app.
use mojiroku_core::models::{ensure_model, model_for_tier, summary_model_url, SummaryTier};
use std::path::PathBuf;

fn main() {
    let dir = PathBuf::from(std::env::args_os().nth(1).expect("models directory"));
    for tier in [SummaryTier::Small, SummaryTier::Medium] {
        let model = model_for_tier(tier);
        assert!(model.adopted && model.thinking);
        ensure_model(model.file, &summary_model_url(model.file), &dir, None)
            .expect("download production summary model");
    }
}
