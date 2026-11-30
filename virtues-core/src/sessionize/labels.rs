//! Gap labels: a person's answers to "same conversation, or a new one?" for
//! gaps between messages, written by `virtues label-gaps` and read by the
//! message sessionizer to fit this server's exchange gap.
//!
//! The file lives in the state root's `evals/` folder ([`eval_dir`]) and names
//! real records, so it stays on the server that made it.

use std::path::{Path, PathBuf};

/// Where evaluation files live: gap labels and the question set
/// `search-eval` reads. In the state root on a server, and in a gitignored
/// folder in a dev checkout.
pub fn eval_dir() -> PathBuf {
    crate::paths::state_path("VIRTUES_EVAL_DIR", "evals", "../.eval-state")
}

/// The gap labels file.
pub fn labels_path() -> PathBuf {
    eval_dir().join("message-gaps.jsonl")
}

/// One labeled gap, as the labels file keeps it.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct GapLabel {
    pub before_id: String,
    pub after_id: String,
    pub gap_seconds: f64,
    /// `true` when the two messages belong to one conversation.
    pub same: bool,
    pub labeled_at: chrono::DateTime<chrono::Utc>,
}

/// The labels in `path`; none when the file does not exist yet.
pub fn read_labels(path: &Path) -> Result<Vec<GapLabel>, Box<dyn std::error::Error + Send + Sync>> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        // No file yet: nothing has been labeled.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            serde_json::from_str(l).map_err(|e| {
                Box::<dyn std::error::Error + Send + Sync>::from(format!("{}: {e}", path.display()))
            })
        })
        .collect()
}

/// Fewer labels than this and a fitted gap would follow a handful of answers,
/// so the default stands.
pub const LABELS_TO_FIT: usize = 30;

/// The gap, in seconds, that best separates "same" answers from "new" ones: the
/// threshold with the fewest labels on the wrong side, where a gap at or past
/// it starts a new exchange. Ties go to the midpoint of the tied range, read on
/// a log scale. `None` with fewer than [`LABELS_TO_FIT`] labels, or when the
/// labels hold only one kind of answer.
pub fn fit_gap(labels: &[GapLabel]) -> Option<f64> {
    if labels.len() < LABELS_TO_FIT || labels.iter().all(|l| l.same) || labels.iter().all(|l| !l.same) {
        return None;
    }
    let mut sorted: Vec<(f64, bool)> = labels.iter().map(|l| (l.gap_seconds, l.same)).collect();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));

    // A threshold between sorted[i - 1] and sorted[i] calls everything from i
    // on "new". Errors = "new" answers below it + "same" answers at or above.
    let total_same = sorted.iter().filter(|(_, s)| *s).count();
    let (mut new_below, mut same_below) = (0usize, 0usize);
    let mut best: Option<(usize, Vec<usize>)> = None;
    for i in 0..=sorted.len() {
        if i > 0 {
            if sorted[i - 1].1 {
                same_below += 1;
            } else {
                new_below += 1;
            }
        }
        let errors = new_below + (total_same - same_below);
        match &mut best {
            Some((e, at)) if errors == *e => at.push(i),
            Some((e, _)) if errors > *e => {}
            _ => best = Some((errors, vec![i])),
        }
    }
    let (_, cuts) = best?;
    let at = |i: usize| -> f64 {
        // The threshold for cut i sits halfway, on a log scale, between the
        // gaps either side of it.
        let lo = if i == 0 { sorted[0].0 } else { sorted[i - 1].0 };
        let hi = if i == sorted.len() { sorted[sorted.len() - 1].0 } else { sorted[i].0 };
        (lo.max(1.0).ln() + hi.max(1.0).ln()) / 2.0
    };
    let first = at(cuts[0]);
    let last = at(*cuts.last()?);
    Some(((first + last) / 2.0).exp())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(gap: f64, same: bool) -> GapLabel {
        GapLabel { before_id: "a".into(), after_id: "b".into(), gap_seconds: gap, same, labeled_at: chrono::Utc::now() }
    }

    #[test]
    fn a_missing_labels_file_is_no_labels() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read_labels(&dir.path().join("none.jsonl")).unwrap().is_empty());
    }

    #[test]
    fn labels_round_trip_through_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gaps.jsonl");
        std::fs::write(&path, format!("{}\n", serde_json::to_string(&label(4200.0, false)).unwrap())).unwrap();
        let read = read_labels(&path).unwrap();
        assert_eq!(read.len(), 1);
        assert!(!read[0].same);
    }

    #[test]
    fn too_few_labels_fit_nothing() {
        let few: Vec<GapLabel> = (0..10).map(|i| label(60.0 * i as f64, i < 5)).collect();
        assert_eq!(fit_gap(&few), None);
    }

    #[test]
    fn clean_labels_fit_between_the_last_same_and_the_first_new() {
        // Invented answers: everything under 40 minutes was the same
        // conversation, everything over 80 minutes a new one.
        let mut labels = Vec::new();
        for i in 0..20 {
            labels.push(label(120.0 + i as f64 * 120.0, true));
            labels.push(label(4800.0 + i as f64 * 600.0, false));
        }
        let gap = fit_gap(&labels).unwrap();
        assert!(gap > 2400.0 && gap < 4800.0, "gap {gap}");
    }

    #[test]
    fn one_kind_of_answer_fits_nothing() {
        let all_same: Vec<GapLabel> = (0..40).map(|i| label(60.0 * (i + 1) as f64, true)).collect();
        assert_eq!(fit_gap(&all_same), None);
    }
}
