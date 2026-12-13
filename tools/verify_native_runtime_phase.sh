#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$repo_root"
export CARGO_BUILD_JOBS=1

cargo fmt --all -- --check
cargo test -p hanacreate-engine sequenced_input_rejects_gaps_duplicates_and_invalid_batches -- --nocapture
cargo test -p hanacreate-renderer tile_provenance_explains_the_brush_identity_and_seed_for_each_contributor -- --nocapture
cargo test -p hanacreate-renderer predictive_tile_plan_prefetches_ahead_at_exact_zoom_density -- --nocapture
cargo test -p hanacreate-renderer adaptive_checkpoint_policy_trades_measured_replay_cost_against_memory_pressure -- --nocapture
cargo test -p hanacreate-storage package_manifest_records_brush_versions_profiles_and_content_closure -- --nocapture
cargo test -p hanacreate-storage manifest_versions_one_through_three_open_and_others_do_not -- --nocapture
cargo test -p procraft-core --lib native_session_bridge -- --nocapture
