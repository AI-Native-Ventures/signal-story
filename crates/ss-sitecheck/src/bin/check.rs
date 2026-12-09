//! `check <dir> <facts.json>`: read a folder into a bundle, lint it, print the
//! report as JSON. Exit code 0 when nothing blocks, 1 when something does,
//! 2 when the input could not be read.
//!
//! The folder is hostile: symlinks are never followed, files over the limits
//! are never read, and the walk stops once the entry limit is passed.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use ss_sitecheck::{check, Bundle, BusinessFacts, Limits};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dir, facts_path] = args.as_slice() else {
        eprintln!("usage: check <dir> <facts.json>");
        return ExitCode::from(2);
    };
    let facts: BusinessFacts = match fs::read_to_string(facts_path)
        .map_err(|e| e.to_string())
        .and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string()))
    {
        Ok(f) => f,
        Err(e) => {
            eprintln!("cannot read facts {facts_path}: {e}");
            return ExitCode::from(2);
        }
    };
    let limits = Limits::default();
    let bundle = match load_dir(Path::new(dir), &limits) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("cannot read folder {dir}: {e}");
            return ExitCode::from(2);
        }
    };
    let report = check(&bundle, &facts, &limits);
    match serde_json::to_string_pretty(&report) {
        Ok(json) => println!("{json}"),
        Err(e) => {
            eprintln!("cannot write report: {e}");
            return ExitCode::from(2);
        }
    }
    if report.has_blocking() {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn load_dir(root: &Path, limits: &Limits) -> std::io::Result<Bundle> {
    let mut bundle = Bundle::with_entry_cap(limits.max_files.saturating_add(1));
    let mut loaded_bytes: u64 = 0;
    let mut pending: Vec<(PathBuf, String, usize)> = vec![(root.to_path_buf(), String::new(), 0)];
    while let Some((dir, prefix, depth)) = pending.pop() {
        for entry in fs::read_dir(&dir)? {
            if bundle.entry_count() > limits.max_files {
                return Ok(bundle);
            }
            let entry = entry?;
            let file_name = entry.file_name();
            let Some(leaf) = file_name.to_str() else {
                bundle.reject(file_name.to_string_lossy(), "non_utf8_name");
                continue;
            };
            let rel = if prefix.is_empty() {
                leaf.to_string()
            } else {
                format!("{prefix}/{leaf}")
            };
            let kind = entry.file_type()?;
            if kind.is_symlink() {
                bundle.reject(rel, "symlink");
            } else if kind.is_dir() {
                if depth >= limits.max_path_depth {
                    bundle.reject(rel, "too_deep");
                } else {
                    pending.push((entry.path(), rel, depth + 1));
                }
            } else if kind.is_file() {
                let len = entry.metadata()?.len();
                if len > limits.max_file_bytes
                    || loaded_bytes.saturating_add(len) > limits.max_total_bytes
                {
                    bundle.skip_oversize(rel, len);
                    continue;
                }
                let mut bytes = Vec::new();
                fs::File::open(entry.path())?
                    .take(limits.max_file_bytes + 1)
                    .read_to_end(&mut bytes)?;
                loaded_bytes = loaded_bytes.saturating_add(bytes.len() as u64);
                bundle.insert(rel, bytes);
            } else {
                bundle.reject(rel, "not_a_regular_file");
            }
        }
    }
    Ok(bundle)
}
