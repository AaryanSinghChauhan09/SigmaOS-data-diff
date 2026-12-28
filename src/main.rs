//! sigmaos-data-diff — unified line diff CLI.

#![forbid(unsafe_code)]

use sigmaos_data_diff_lib as dd;
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
sigmaos-data-diff — compare text files line-by-line (unified diff)

Usage: sigmaos-data-diff [OPTIONS] FILE1 FILE2
       sigmaos-data-diff [OPTIONS] - FILE2   (FILE1 = stdin, use -)

Options:
  -u, --unified          unified format (default)
  -U N, --unified=N      unified with N context lines (default 3)
  -q, --brief            report only whether files differ
      --label1 LABEL     header label for FILE1
      --label2 LABEL     header label for FILE2
      --json             emit JSON hunks instead of text
      --help             show this help
      --version          print version

Exit status: 0 = identical, 1 = differ, 2 = error.
";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut context = 3usize;
    let mut brief = false;
    let mut unified = true;
    let mut json = false;
    let mut label1: Option<String> = None;
    let mut label2: Option<String> = None;
    let mut files: Vec<String> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        match a.as_str() {
            "--help" | "-h" => {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--version" => {
                println!("sigmaos-data-diff {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            "-u" => unified = true,
            _ if a.starts_with("-U") && a.len() > 2 => {
                let v = &a[2..];
                match v.parse::<usize>() {
                    Ok(n) => context = n,
                    Err(_) => {
                        eprintln!("sigmaos-data-diff: invalid context '{v}'");
                        return ExitCode::from(2);
                    }
                }
            }
            "-q" | "--brief" => brief = true,
            "--json" => json = true,
            "-U" | "--unified" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    eprintln!("sigmaos-data-diff: -U requires a number");
                    return ExitCode::from(2);
                };
                match v.parse::<usize>() {
                    Ok(n) => context = n,
                    Err(_) => {
                        eprintln!("sigmaos-data-diff: invalid context '{v}'");
                        return ExitCode::from(2);
                    }
                }
            }
            _ if a.starts_with("--unified=") => {
                let v = &a["--unified=".len()..];
                match v.parse::<usize>() {
                    Ok(n) => context = n,
                    Err(_) => {
                        eprintln!("sigmaos-data-diff: invalid context '{v}'");
                        return ExitCode::from(2);
                    }
                }
            }
            "--label1" => {
                i += 1;
                label1 = args.get(i).cloned();
            }
            "--label2" => {
                i += 1;
                label2 = args.get(i).cloned();
            }
            _ if a.starts_with('-') && a != "-" => {
                eprintln!("sigmaos-data-diff: unknown option: {a}");
                return ExitCode::from(2);
            }
            _ => files.push(a.clone()),
        }
        i += 1;
    }

    if !unified {
        eprintln!("sigmaos-data-diff: only unified format is supported");
        return ExitCode::from(2);
    }
    if files.len() != 2 {
        eprintln!("sigmaos-data-diff: exactly two files required");
        return ExitCode::from(2);
    }

    // Read inputs ("-" = stdin).
    let read = |f: &str| -> Result<String, dd::DiffError> {
        if f == "-" {
            use std::io::Read;
            let mut buf = String::new();
            std::io::stdin()
                .read_to_string(&mut buf)
                .map_err(dd::DiffError::Io)?;
            Ok(buf)
        } else {
            let bytes = std::fs::read(PathBuf::from(f))?;
            String::from_utf8(bytes).map_err(|_| dd::DiffError::NotText(f.to_string()))
        }
    };

    let (old_text, new_text) = match (read(&files[0]), read(&files[1])) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("sigmaos-data-diff: {e}");
            return ExitCode::from(2);
        }
    };

    let (_, hunks) = dd::compare_texts(&old_text, &new_text, context);

    if brief {
        if hunks.is_empty() {
            println!("Files {} and {} are identical", files[0], files[1]);
        } else {
            println!("Files {} and {} differ", files[0], files[1]);
        }
        return if hunks.is_empty() {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(1)
        };
    }

    if json {
        print!("{}", render_json(&hunks));
    } else {
        let l1 = label1.unwrap_or_else(|| files[0].clone());
        let l2 = label2.unwrap_or_else(|| files[1].clone());
        print!("{}", dd::render_full(&l1, &l2, &hunks));
    }

    if hunks.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn render_json(hunks: &[dd::Hunk]) -> String {
    let mut s = String::from("[\n");
    for (i, h) in hunks.iter().enumerate() {
        if i > 0 {
            s.push_str(",\n");
        }
        s.push_str(&format!(
            "  {{\"old_start\":{},\"old_count\":{},\"new_start\":{},\"new_count\":{},\"ops\":[",
            h.old_start, h.old_count, h.new_start, h.new_count
        ));
        for (j, op) in h.ops.iter().enumerate() {
            if j > 0 {
                s.push(',');
            }
            let (tag, text) = match op {
                dd::Op::Equal(l) => ("equal", l),
                dd::Op::Delete(l) => ("delete", l),
                dd::Op::Insert(l) => ("insert", l),
            };
            s.push_str(&format!("{{\"op\":\"{tag}\",\"text\":{}}}", json_str(text)));
        }
        s.push_str("]}");
    }
    s.push_str("\n]\n");
    s
}

fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
