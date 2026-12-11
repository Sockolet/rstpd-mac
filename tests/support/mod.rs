//! A minimal runner for the GUI test targets, which use `harness = false`.
//!
//! AppKit only creates windows on the process main thread, while libtest runs every
//! test on a worker thread. These targets therefore run their tests from `main`, and
//! this runner keeps the parts of libtest's command line that matter for them: name
//! filters, `--exact`, `--skip`, `--list` and `--ignored`.

use rstpd::cocoa::AutoreleasePool;

/// libtest options that take their value as the next argument.
const OPTIONS_WITH_VALUES: &[&str] = &[
    "--color",
    "--format",
    "--logfile",
    "--shuffle-seed",
    "--test-threads",
    "-Z",
];

pub fn run(tests: &[(&str, fn())]) {
    let mut filters = Vec::new();
    let mut skips = Vec::new();
    let mut exact = false;
    let mut list = false;
    let mut ignored_only = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--exact" => exact = true,
            "--list" => list = true,
            "--ignored" => ignored_only = true,
            "--skip" => skips.extend(args.next()),
            option if OPTIONS_WITH_VALUES.contains(&option) => {
                args.next();
            }
            option if option.starts_with('-') => {}
            filter => filters.push(filter.to_owned()),
        }
    }
    let matches = |name: &str, pattern: &str| {
        if exact {
            name == pattern
        } else {
            name.contains(pattern)
        }
    };
    let selected: Vec<_> = tests
        .iter()
        .filter(|(name, _)| filters.is_empty() || filters.iter().any(|f| matches(name, f)))
        .filter(|(name, _)| !skips.iter().any(|s| matches(name, s)))
        // None of these tests are ignored, so `--ignored` selects none of them.
        .filter(|_| !ignored_only)
        .collect();
    if list {
        for (name, _) in &selected {
            println!("{name}: test");
        }
        return;
    }
    println!("\nrunning {} tests", selected.len());
    for (name, test) in &selected {
        // No run loop drains autoreleased AppKit objects here, so scope each test.
        let pool = AutoreleasePool::new();
        test();
        drop(pool);
        println!("test {name} ... ok");
    }
    println!(
        "\ntest result: ok. {} passed; 0 failed; 0 ignored; 0 measured; {} filtered out\n",
        selected.len(),
        tests.len() - selected.len()
    );
}
