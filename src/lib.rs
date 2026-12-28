//! data-diff — line-based diff engine for SigmaOS.
//!
//! Patience-diff algorithm: unique common lines anchor the alignment,
//! longest-increasing-subsequence keeps anchors ordered, and small
//! anchor-free regions fall back to LCS dynamic programming. Emits
//! unified (`diff -u`-style) hunks with configurable context.
//!
//! Inspired by GNU diffutils unified format; clean-room Rust.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;

/// Diff errors.
#[derive(Debug, thiserror::Error)]
pub enum DiffError {
    /// I/O failure.
    #[error("io: {0}")]
    Io(#[from] io::Error),
    /// Input is not valid UTF-8 text.
    #[error("input is not valid UTF-8: {0}")]
    NotText(String),
}

/// One aligned row: line from old, new, or both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    /// Line present in both at same position.
    Equal(String),
    /// Line only in old.
    Delete(String),
    /// Line only in new.
    Insert(String),
}

/// A hunk of changes with surrounding context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    /// 1-based old start line.
    pub old_start: usize,
    /// Count of old lines covered (context + deletions).
    pub old_count: usize,
    /// 1-based new start line.
    pub new_start: usize,
    /// Count of new lines covered (context + insertions).
    pub new_count: usize,
    /// The ops in this hunk (Equal/Delete/Insert).
    pub ops: Vec<Op>,
}

/// Read a file as lines (strips `\n`, keeps `\r` if present — caller
/// decides on `--strip-cr`). Errors on invalid UTF-8.
pub fn read_lines(path: &Path) -> Result<Vec<String>, DiffError> {
    let bytes = fs::read(path)?;
    let text =
        String::from_utf8(bytes).map_err(|_| DiffError::NotText(path.display().to_string()))?;
    Ok(split_lines(&text))
}

/// Split text into lines without terminators. A trailing newline does
/// not produce a phantom empty line (POSIX text semantics).
pub fn split_lines(text: &str) -> Vec<String> {
    text.lines().map(|s| s.to_string()).collect()
}

/// Half-open line range within one sequence.
#[derive(Debug, Clone, Copy)]
struct Span {
    s: usize,
    e: usize,
}

/// Compute the edit script between two line sequences using patience
/// diff. Returns ops in order.
pub fn diff_lines(old: &[String], new: &[String]) -> Vec<Op> {
    let mut ops = Vec::new();
    diff_range(
        old,
        new,
        Span { s: 0, e: old.len() },
        Span { s: 0, e: new.len() },
        &mut ops,
        0,
    );
    ops
}

fn diff_range(old: &[String], new: &[String], os: Span, ns: Span, ops: &mut Vec<Op>, depth: usize) {
    let (mut os_i, oe) = (os.s, os.e);
    let (mut ns_i, ne) = (ns.s, ns.e);
    // Common prefix → Equal ops.
    while os_i < oe && ns_i < ne && old[os_i] == new[ns_i] {
        ops.push(Op::Equal(old[os_i].clone()));
        os_i += 1;
        ns_i += 1;
    }
    // Common suffix → remember bounds, emit after the changed region.
    let mut send_o = oe;
    let mut send_n = ne;
    while send_o > os_i && send_n > ns_i && old[send_o - 1] == new[send_n - 1] {
        send_o -= 1;
        send_n -= 1;
    }

    if os_i == send_o {
        for l in &new[ns_i..send_n] {
            ops.push(Op::Insert(l.clone()));
        }
    } else if ns_i == send_n {
        for l in &old[os_i..send_o] {
            ops.push(Op::Delete(l.clone()));
        }
    } else {
        let anchors = patience_anchors(&old[os_i..send_o], &new[ns_i..send_n]);
        if anchors.is_empty() || depth > 64 {
            lcs_fallback(old, os_i, send_o, new, ns_i, send_n, ops);
        } else {
            let mut cur_o = os_i;
            let mut cur_n = ns_i;
            for &(ao, an) in &anchors {
                let ao_abs = os_i + ao;
                let an_abs = ns_i + an;
                diff_range(
                    old,
                    new,
                    Span {
                        s: cur_o,
                        e: ao_abs,
                    },
                    Span {
                        s: cur_n,
                        e: an_abs,
                    },
                    ops,
                    depth + 1,
                );
                ops.push(Op::Equal(old[ao_abs].clone()));
                cur_o = ao_abs + 1;
                cur_n = an_abs + 1;
            }
            diff_range(
                old,
                new,
                Span {
                    s: cur_o,
                    e: send_o,
                },
                Span {
                    s: cur_n,
                    e: send_n,
                },
                ops,
                depth + 1,
            );
        }
    }

    // Suffix equals (old[send_o..oe] == new[send_n..ne] pairwise).
    for l in &old[send_o..oe] {
        ops.push(Op::Equal(l.clone()));
    }
}

/// Find anchor pairs (old_idx, new_idx) of lines that occur exactly
/// once in each range, ordered by LIS on new positions.
fn patience_anchors(old: &[String], new: &[String]) -> Vec<(usize, usize)> {
    let mut old_pos: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut new_pos: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, l) in old.iter().enumerate() {
        old_pos.entry(l.as_str()).or_default().push(i);
    }
    for (i, l) in new.iter().enumerate() {
        new_pos.entry(l.as_str()).or_default().push(i);
    }
    // candidates: line unique in both
    let mut cand: Vec<(usize, usize)> = Vec::new();
    for (line, ops_) in &old_pos {
        if ops_.len() == 1 {
            if let Some(nps) = new_pos.get(*line) {
                if nps.len() == 1 {
                    cand.push((ops_[0], nps[0]));
                }
            }
        }
    }
    // sort by old pos, LIS on new pos
    cand.sort();
    lis_pairs(cand)
}

/// Longest increasing subsequence over the `b` coordinate.
fn lis_pairs(pairs: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    if pairs.is_empty() {
        return pairs;
    }
    // patience sorting: tails[k] = index into pairs of smallest tail
    // for LIS length k+1
    let mut tails: Vec<usize> = Vec::new();
    let mut prev: Vec<Option<usize>> = vec![None; pairs.len()];
    for (i, &(_, b)) in pairs.iter().enumerate() {
        // binary search: first tail with b' >= b → replace
        let mut lo = 0usize;
        let mut hi = tails.len();
        while lo < hi {
            let mid = (lo + hi) / 2;
            if pairs[tails[mid]].1 < b {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        if lo > 0 {
            prev[i] = Some(tails[lo - 1]);
        }
        if lo == tails.len() {
            tails.push(i);
        } else {
            tails[lo] = i;
        }
    }
    let mut out = Vec::new();
    let mut cur = tails.last().copied();
    while let Some(i) = cur {
        out.push(pairs[i]);
        cur = prev[i];
    }
    out.reverse();
    out
}

/// LCS fallback for small regions via DP; larger regions emit
/// delete-all + insert-all (documented degradation).
fn lcs_fallback(
    old: &[String],
    os: usize,
    oe: usize,
    new: &[String],
    ns: usize,
    ne: usize,
    ops: &mut Vec<Op>,
) {
    let n = oe - os;
    let m = ne - ns;
    if n == 0 || m == 0 || n.saturating_mul(m) > 4_000_000 {
        for l in &old[os..oe] {
            ops.push(Op::Delete(l.clone()));
        }
        for l in &new[ns..ne] {
            ops.push(Op::Insert(l.clone()));
        }
        return;
    }
    // DP LCS lengths
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if old[os + i] == new[ns + j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0usize, 0usize);
    while i < n && j < m {
        if old[os + i] == new[ns + j] {
            ops.push(Op::Equal(old[os + i].clone()));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            ops.push(Op::Delete(old[os + i].clone()));
            i += 1;
        } else {
            ops.push(Op::Insert(new[ns + j].clone()));
            j += 1;
        }
    }
    while i < n {
        ops.push(Op::Delete(old[os + i].clone()));
        i += 1;
    }
    while j < m {
        ops.push(Op::Insert(new[ns + j].clone()));
        j += 1;
    }
    // index loops here are over dp coordinates, not slices — fine
}

/// Group ops into hunks with `context` equal lines around changes.
pub fn hunks(ops: &[Op], context: usize) -> Vec<Hunk> {
    // find change indices
    let mut change_idx: Vec<usize> = Vec::new();
    for (i, op) in ops.iter().enumerate() {
        if !matches!(op, Op::Equal(_)) {
            change_idx.push(i);
        }
    }
    if change_idx.is_empty() {
        return Vec::new();
    }
    // merge change regions separated by <= 2*context equals
    let mut regions: Vec<(usize, usize)> = Vec::new(); // op-index ranges incl context
    let mut start = change_idx[0].saturating_sub(context);
    let mut end = (change_idx[0] + 1 + context).min(ops.len());
    for &ci in &change_idx[1..] {
        let s = ci.saturating_sub(context);
        let e = (ci + 1 + context).min(ops.len());
        if s <= end {
            end = end.max(e);
        } else {
            regions.push((start, end));
            start = s;
            end = e;
        }
    }
    regions.push((start, end));

    // compute old/new line numbers
    let mut old_ln = 1usize;
    let mut new_ln = 1usize;
    // prefix counts up to each op index — compute lazily per hunk
    let mut line_at: Vec<(usize, usize)> = Vec::with_capacity(ops.len() + 1);
    for op in ops {
        line_at.push((old_ln, new_ln));
        match op {
            Op::Equal(_) => {
                old_ln += 1;
                new_ln += 1;
            }
            Op::Delete(_) => old_ln += 1,
            Op::Insert(_) => new_ln += 1,
        }
    }
    line_at.push((old_ln, new_ln));

    let mut out = Vec::new();
    for (s, e) in regions {
        let (os, ns) = line_at[s];
        let (oe, ne) = line_at[e];
        let old_count = oe.saturating_sub(os);
        let new_count = ne.saturating_sub(ns);
        if old_count == 0 && new_count == 0 {
            continue;
        }
        // GNU prints start-1 when count is 0
        let old_start = if old_count == 0 {
            os.saturating_sub(1)
        } else {
            os
        };
        let new_start = if new_count == 0 {
            ns.saturating_sub(1)
        } else {
            ns
        };
        out.push(Hunk {
            old_start,
            old_count,
            new_start,
            new_count,
            ops: ops[s..e].to_vec(),
        });
    }
    out
}

/// Render unified diff body (without file headers).
pub fn render_unified(hunks: &[Hunk]) -> String {
    let mut out = String::new();
    for h in hunks {
        out.push_str(&format!(
            "@@ -{},{} +{},{} @@\n",
            h.old_start, h.old_count, h.new_start, h.new_count
        ));
        for op in &h.ops {
            match op {
                Op::Equal(l) => {
                    out.push(' ');
                    out.push_str(l);
                    out.push('\n');
                }
                Op::Delete(l) => {
                    out.push('-');
                    out.push_str(l);
                    out.push('\n');
                }
                Op::Insert(l) => {
                    out.push('+');
                    out.push_str(l);
                    out.push('\n');
                }
            }
        }
    }
    out
}

/// Render full unified diff with `---`/`+++` headers.
pub fn render_full(old_label: &str, new_label: &str, hunks: &[Hunk]) -> String {
    if hunks.is_empty() {
        return String::new();
    }
    let mut out = format!("--- {old_label}\n+++ {new_label}\n");
    out.push_str(&render_unified(hunks));
    out
}

/// Compare two texts end-to-end; returns (ops, hunks).
pub fn compare_texts(old: &str, new: &str, context: usize) -> (Vec<Op>, Vec<Hunk>) {
    let o = split_lines(old);
    let n = split_lines(new);
    let ops = diff_lines(&o, &n);
    let h = hunks(&ops, context);
    (ops, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_is_empty() {
        let (ops, h) = compare_texts("a\nb\nc\n", "a\nb\nc\n", 3);
        assert!(h.is_empty());
        assert_eq!(ops.len(), 3);
        assert!(ops.iter().all(|o| matches!(o, Op::Equal(_))));
    }

    #[test]
    fn simple_change() {
        let (ops, h) = compare_texts("a\nb\nc\n", "a\nX\nc\n", 1);
        assert_eq!(h.len(), 1);
        let hk = &h[0];
        assert_eq!(hk.old_count, 3);
        assert_eq!(hk.new_count, 3);
        let s = render_unified(&h);
        assert!(s.contains("-b\n"));
        assert!(s.contains("+X\n"));
        let _ = ops;
    }

    #[test]
    fn pure_insert() {
        let (_, h) = compare_texts("a\nc\n", "a\nb\nc\n", 3);
        assert_eq!(h.len(), 1);
        assert!(render_unified(&h).contains("+b"));
    }

    #[test]
    fn pure_delete() {
        let (_, h) = compare_texts("a\nb\nc\n", "a\nc\n", 3);
        assert_eq!(h.len(), 1);
        assert!(render_unified(&h).contains("-b"));
    }

    #[test]
    fn context_splits_hunks() {
        // changes far apart → 2 hunks with context=1
        let old = "1\n2\n3\n4\n5\n6\n7\n8\n9\n";
        let new = "A\n2\n3\n4\n5\n6\n7\n8\nB\n";
        let (_, h) = compare_texts(old, new, 1);
        assert_eq!(h.len(), 2, "hunks: {h:?}");
    }

    #[test]
    fn patience_anchor_case() {
        // classic patience scenario: moved block
        let old = "a\nb\nc\nd\ne\n";
        let new = "a\nd\ne\nb\nc\n";
        let (_, h) = compare_texts(old, new, 3);
        assert!(!h.is_empty());
    }

    #[test]
    fn empty_vs_content() {
        let (_, h) = compare_texts("", "x\ny\n", 3);
        assert_eq!(h.len(), 1);
        let s = render_unified(&h);
        assert!(s.contains("+x") && s.contains("+y"));
    }

    #[test]
    fn lis_pairs_orders() {
        let pairs = vec![(0, 5), (1, 2), (2, 7), (3, 4)];
        let lis = lis_pairs(pairs);
        // LIS on b: (1,2),(3,4) or (0,5)... b seq 5,2,7,4 → LIS len2: (2,7)?
        // valid LIS: (1,2),(2,7) or (1,2),(3,4) or (0,5),(2,7)
        assert!(lis.len() >= 2);
        let bs: Vec<usize> = lis.iter().map(|p| p.1).collect();
        let mut sorted = bs.clone();
        sorted.sort();
        assert_eq!(bs, sorted, "LIS must be increasing: {lis:?}");
    }
}
