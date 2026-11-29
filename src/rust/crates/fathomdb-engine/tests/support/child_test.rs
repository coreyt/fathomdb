use std::fs::File;
use std::path::Path;
use std::process::Stdio;

/// Convert a test function name inside a standalone or grouped integration-test
/// crate into the exact `--exact` filter expected by `libtest`.
///
/// Inside `tests/<group>/main.rs` with `mod foo;`, `module_path!()` evaluates
/// to `<group>::foo` while `libtest` registers `fn bar` as `foo::bar`.
pub(crate) fn child_exact_name(module_path: &str, test_fn: &str) -> String {
    match module_path.split_once("::") {
        Some((_, submod)) => format!("{submod}::{test_fn}"),
        None => test_fn.to_owned(),
    }
}

/// Create a file-backed `Stdio` sink so spawned crash-children and `try_wait()`
/// loops never inherit parent stdout (avoiding `running 1 test` desync in
/// `feature_complete.py::scan_output`) and never block on full OS pipes.
pub(crate) fn stdio_file(path: &Path) -> Stdio {
    Stdio::from(File::create(path).expect("create child capture file"))
}

/// Assert that a spawned `libtest` child actually executed the requested
/// `--exact` test rather than silently passing with `0 passed`.
pub(crate) fn assert_child_ran_one_test(stdout: &str, exact_name: &str) {
    assert!(
        stdout.contains("running 1 test"),
        "expected child `--exact {exact_name}` to execute 1 test, got stdout:\n{stdout}"
    );
}
