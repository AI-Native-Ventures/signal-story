//! Who may queue a job.
//!
//! `jobs::enqueue` is `pub(crate)` and no HTTP route calls it, so an agent (or anything holding a
//! job token) cannot queue work. This file makes that a checked rule: [`ENQUEUE_ALLOWED`] lists
//! the source files that may call it, and a test scans every non-test source file of the relay and
//! fails when one outside the list names it. Each later phase adds the file it calls `enqueue`
//! from, with one line here, in its own task.

/// The files that may call `jobs::enqueue`, by file name.
pub const ENQUEUE_ALLOWED: &[&str] = &["campaigns.rs", "daily_lists.rs", "inbound.rs", "jobs.rs"];

#[cfg(test)]
mod tests {
    use super::ENQUEUE_ALLOWED;
    use std::path::{Path, PathBuf};

    /// Every `.rs` file under `dir`, recursively.
    fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("read a source directory") {
            let path = entry.expect("a directory entry").path();
            if path.is_dir() {
                rust_files(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    /// Test code may queue jobs to set a scene: files named `*_tests.rs` and `tests.rs`, and
    /// anything under a `tests` directory.
    fn is_test_file(path: &Path) -> bool {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        name == "tests.rs"
            || name.ends_with("_tests.rs")
            || path.components().any(|c| c.as_os_str() == "tests")
    }

    /// The source with every `//` comment removed (a doc comment that names the function is not a
    /// call).
    fn without_comments(source: &str) -> String {
        source
            .lines()
            .map(|line| line.split("//").next().unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Does this source reach the queue's `enqueue`? Any path that names it (`jobs::enqueue`), any
    /// import list that holds it (`jobs::{self, enqueue}`) and any glob import (`jobs::*`)
    /// counts, so a `use` followed by a bare `enqueue(` call is caught as well.
    fn names_enqueue(source: &str) -> bool {
        let needle = concat!("jobs", "::");
        let source = without_comments(source);
        source.match_indices(needle).any(|(at, _)| {
            let rest = &source[at + needle.len()..];
            if rest.starts_with("enqueue") || rest.starts_with('*') {
                return true;
            }
            match (rest.starts_with('{'), rest.find('}')) {
                (true, Some(end)) => {
                    let list = &rest[..end];
                    list.contains("enqueue") || list.contains('*')
                }
                _ => false,
            }
        })
    }

    #[test]
    fn the_scan_notices_every_way_to_name_enqueue() {
        for hit in [
            "super::jobs::enqueue(&mut tx, spec, origin)",
            "use crate::ss::jobs::enqueue;",
            "use super::jobs::{self, enqueue};",
            "use super::jobs::{claim,\n enqueue as queue};",
            "use super::jobs::*;",
        ] {
            assert!(names_enqueue(hit), "{hit}");
        }
        for miss in [
            "// jobs::enqueue( is not called here",
            "use super::jobs::{claim, fail};",
            "let enqueued = 1;",
            "use super::jobs::claim;",
        ] {
            assert!(!names_enqueue(miss), "{miss}");
        }
    }

    #[test]
    fn the_list_is_plain_file_names_without_repeats() {
        let mut seen = std::collections::BTreeSet::new();
        for name in ENQUEUE_ALLOWED {
            assert!(
                name.ends_with(".rs") && !name.contains('/') && !name.contains('\\'),
                "{name} is not a plain file name"
            );
            assert!(seen.insert(*name), "{name} is listed twice");
        }
    }

    /// Guard: no route lets an agent enqueue, because no code outside the list calls the function
    /// that does.
    #[test]
    fn enqueue_is_called_only_from_the_listed_files() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        rust_files(&src, &mut files);
        assert!(files.len() > 50, "the scan found the relay sources");
        let offenders: Vec<String> = files
            .iter()
            .filter(|path| !is_test_file(path))
            .filter(|path| {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                // This file's own tests spell out the strings they look for.
                !ENQUEUE_ALLOWED.contains(&name) && name != "jobs_allowlist.rs"
            })
            .filter(|path| {
                names_enqueue(&std::fs::read_to_string(path).expect("read a source file"))
            })
            .map(|path| path.display().to_string())
            .collect();
        assert!(
            offenders.is_empty(),
            "these files name jobs::enqueue but are not in ENQUEUE_ALLOWED: {offenders:?}"
        );
    }
}
