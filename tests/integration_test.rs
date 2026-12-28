//! CLI-level tests for sigmaos-data-diff (AAA).

use std::fs;
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_sigmaos-data-diff")
}

fn tmpdir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("ddiff-{tag}-{}", std::process::id()));
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn help_exits_zero() {
    let out = Command::new(bin()).arg("--help").output().unwrap();
    assert!(out.status.success());
}

#[test]
fn identical_files_exit_zero() {
    let d = tmpdir("same");
    fs::write(d.join("a"), "x\ny\n").unwrap();
    fs::write(d.join("b"), "x\ny\n").unwrap();
    let out = Command::new(bin())
        .args([d.join("a").to_str().unwrap(), d.join("b").to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty());
}

#[test]
fn differing_files_exit_one_with_hunks() {
    let d = tmpdir("diff");
    fs::write(d.join("a"), "a\nb\nc\n").unwrap();
    fs::write(d.join("b"), "a\nX\nc\n").unwrap();
    let out = Command::new(bin())
        .args([d.join("a").to_str().unwrap(), d.join("b").to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(s.contains("@@"), "got: {s}");
    assert!(s.contains("-b") && s.contains("+X"));
}

#[test]
fn brief_mode() {
    let d = tmpdir("brief");
    fs::write(d.join("a"), "1\n").unwrap();
    fs::write(d.join("b"), "2\n").unwrap();
    let out = Command::new(bin())
        .args([
            "-q",
            d.join("a").to_str().unwrap(),
            d.join("b").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stdout).contains("differ"));
}

#[test]
fn missing_file_exit_two() {
    let out = Command::new(bin())
        .args(["/nonexistent-xyz", "/nonexistent-xyz2"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn wrong_arg_count_exit_two() {
    let out = Command::new(bin()).args(["only-one"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn json_output_parses() {
    let d = tmpdir("json");
    fs::write(d.join("a"), "a\nb\n").unwrap();
    fs::write(d.join("b"), "a\nc\n").unwrap();
    let out = Command::new(bin())
        .args([
            "--json",
            d.join("a").to_str().unwrap(),
            d.join("b").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let s = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value = serde_json::from_str(&s).unwrap();
    assert!(v.is_array());
}

#[test]
fn stdin_dash_works() {
    use std::io::Write;
    let d = tmpdir("stdin");
    fs::write(d.join("b"), "hello\n").unwrap();
    let mut child = Command::new(bin())
        .args(["-", d.join("b").to_str().unwrap()])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.as_mut().unwrap().write_all(b"hello\n").unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
}
