# SigmaOS-SigmaOS-data-diff

Line-based text diff for SigmaOS — patience-diff engine emitting
unified (`diff -u`-style) hunks.

## Usage

```sh
sigmaos-data-diff old.txt new.txt          # unified diff, exit 1 if differ
sigmaos-data-diff -U0 a b                  # zero context
sigmaos-data-diff -q a b                   # brief: identical/differ
sigmaos-data-diff --json a b               # JSON hunks
sigmaos-data-diff --label1 X --label2 Y a b
sigmaos-data-diff - b < input              # stdin as old file
```

Exit status: 0 identical, 1 differ, 2 error (diffutils convention).

## Implementation

- `src/lib.rs` — patience diff: lines unique in both sequences anchor
  the alignment; LIS (patience sorting + binary search) keeps anchors
  ordered; anchor-free regions ≤ ~2000×2000 cells fall back to LCS
  DP, larger ones degrade to delete-all/insert-all (documented).
  Common prefix/suffix trimmed first. `hunks()` merges changes within
  `2×context` equals; `render_unified`/`render_full` emit `@@ -a,b +c,d @@`.
- `src/main.rs` — CLI; `#![forbid(unsafe_code)]`.

## Differences vs GNU diff

- Algorithm is patience+LCS, not Myers — alignments can differ on
  ambiguous inputs (both are valid minimal-ish scripts); hunk output
  verified to apply cleanly with `patch`.
- No timestamps in `---`/`+++` headers (labels only), no `--normal`/
  `--context`/`--ed` formats, no directory recursion, no `-r`.
- Text-only: binary or non-UTF-8 input is rejected with exit 2.

## License

GPL-3.0-or-later.
