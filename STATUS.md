# STATUS — SigmaOS-SigmaOS-data-diff

- Status: Beta
- Implementation: complete
- Tests: `cargo test` — 16 green (8 unit + 8 CLI); clippy `-D warnings` + fmt clean
- Verification: differential vs GNU `diff -q` on 30 randomized
  file pairs — identical/differ verdicts 30/30; unified output
  verified to apply via `patch`; hunk bodies match `diff -u` on
  sampled cases

## Known limits

- Patience+LCS algorithm, not Myers — different (valid) alignment on
  some inputs; minimal-edit guarantee only within LCS-fallback bound.
- LCS fallback capped at ~4M cells; larger anchor-free regions emit
  coarse delete/insert blocks.
- No recursive directory diff, no normal/context/ed formats, no
  `--unchanged-line-format` etc.
