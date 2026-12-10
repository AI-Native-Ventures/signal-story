//! The checks. `run` is the whole pipeline; each submodule owns one kind of
//! finding. Names and sizes are judged first, so hostile input is bounded
//! before any file content is touched.

mod css;
mod facts;
mod files;
mod html;
mod images;
mod urls;

use std::collections::HashMap;

use crate::{Bundle, BusinessFacts, Code, Finding, Limits, Report, MAX_FINDINGS};

/// Longest text a finding carries from agent-supplied content.
const CLIP: usize = 120;

/// Collects findings, bounded.
pub(crate) struct Sink {
    findings: Vec<Finding>,
    per_code: HashMap<Code, usize>,
    truncated: bool,
}

/// Most findings kept per code, so one noisy code cannot hide the others.
const PER_CODE_CAP: usize = 40;

impl Sink {
    fn new() -> Self {
        Self {
            findings: Vec::new(),
            per_code: HashMap::new(),
            truncated: false,
        }
    }

    /// True when this code already holds its cap, so more findings of it are
    /// dropped and need not be worked out.
    pub(crate) fn full(&self, code: Code) -> bool {
        self.per_code.get(&code).is_some_and(|n| *n >= PER_CODE_CAP)
    }

    /// Like `push`, but the detail is only built when the code still has room.
    pub(crate) fn push_lazy(
        &mut self,
        code: Code,
        file: Option<&str>,
        detail: impl FnOnce() -> String,
    ) {
        if self.full(code) {
            self.truncated = true;
            return;
        }
        self.push(code, file, &detail());
    }

    /// Add a finding. `file` and `detail` may carry agent-supplied text, so
    /// both are cleaned and clipped here.
    pub(crate) fn push(&mut self, code: Code, file: Option<&str>, detail: &str) {
        let seen = self.per_code.entry(code).or_insert(0);
        if *seen >= PER_CODE_CAP {
            self.truncated = true;
            return;
        }
        *seen += 1;
        self.findings.push(Finding {
            code,
            blocking: code.is_blocking(),
            file: file.map(clean),
            detail: clean(detail),
        });
    }

    fn finish(mut self) -> Report {
        self.findings.sort_by(|a, b| {
            (!a.blocking, a.code, &a.file, &a.detail).cmp(&(
                !b.blocking,
                b.code,
                &b.file,
                &b.detail,
            ))
        });
        self.findings.dedup();
        if self.findings.len() > MAX_FINDINGS {
            self.findings.truncate(MAX_FINDINGS);
            self.truncated = true;
        }
        Report {
            findings: self.findings,
            truncated: self.truncated,
        }
    }
}

/// Replace control characters and clip to [`CLIP`] characters.
pub(crate) fn clean(text: &str) -> String {
    let mut out: String = text
        .chars()
        .take(CLIP)
        .map(|c| if c.is_control() { '?' } else { c })
        .collect();
    if text.chars().nth(CLIP).is_some() {
        out.push_str("...");
    }
    out
}

pub(crate) fn run(bundle: &Bundle, facts: &BusinessFacts, limits: &Limits) -> Report {
    let mut sink = Sink::new();

    // Gate: a breach stops everything, so a bomb costs one pass over counts.
    if !files::within_limits(bundle, limits, &mut sink) {
        return sink.finish();
    }

    let clean_names = files::check_names(bundle, limits, &mut sink);
    files::check_structure(bundle, limits, &clean_names, &mut sink);

    let summary = html::scan_all(bundle, limits, facts, &clean_names, &mut sink);
    facts::judge(&summary, facts, &mut sink);

    sink.finish()
}
