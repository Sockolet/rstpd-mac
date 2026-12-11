//! Runs the in-crate AppKit workflow test on the process main thread.
//!
//! libtest executes tests on worker threads, but AppKit only allows windows to be
//! created on the main thread, so this target uses `harness = false`.

mod support;

fn main() {
    support::run(&[(
        "macos_workflows_preserve_editing_features_and_recovery",
        rstpd::ui::tests::macos_workflows_preserve_editing_features_and_recovery,
    )]);
}
