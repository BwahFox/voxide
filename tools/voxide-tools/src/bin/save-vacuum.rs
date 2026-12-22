//! Vacuum (repack) VoXide edit sections on a raw PS1 memory-card image.
//!
//! Usage: `save-vacuum <in.mcd> <out.mcd> [--world <card-file-name>]`
//!
//! The repack is conservative: a file keeps its stored bytes unless the
//! global greedy box pass strictly reduces its record count.

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(in_path) = args.next() else {
        eprintln!("usage: save-vacuum <in.mcd> <out.mcd> [--world <file>]");
        std::process::exit(2);
    };
    let Some(out_path) = args.next() else {
        eprintln!("usage: save-vacuum <in.mcd> <out.mcd> [--world <file>]");
        std::process::exit(2);
    };
    let mut filter: Option<String> = None;
    while let Some(arg) = args.next() {
        if arg == "--world" {
            let Some(name) = args.next() else {
                eprintln!("--world needs a card file name");
                std::process::exit(2);
            };
            filter = Some(name);
        } else {
            eprintln!("unknown argument {arg}");
            std::process::exit(2);
        }
    }
    let image = match std::fs::read(&in_path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("save-vacuum: {in_path}: {e}");
            std::process::exit(1);
        }
    };
    let (out, reports) = match voxide_tools::save::vacuum_card(&image, filter.as_deref()) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("save-vacuum: {in_path}: {e}");
            std::process::exit(1);
        }
    };
    let out_path_buf = std::path::PathBuf::from(&out_path);
    let tmp = out_path_buf.with_file_name(format!(
        ".{}.tmp",
        out_path_buf
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("card")
    ));
    if let Some(parent) = out_path_buf.parent() {
        if !parent.as_os_str().is_empty() {
            if let Err(e) = std::fs::create_dir_all(parent) {
                eprintln!("save-vacuum: {out_path}: {e}");
                std::process::exit(1);
            }
        }
    }
    if let Err(e) = std::fs::write(&tmp, &out).and_then(|_| std::fs::rename(&tmp, &out_path_buf)) {
        eprintln!("save-vacuum: {out_path}: {e}");
        std::process::exit(1);
    }
    if reports.is_empty() {
        println!("no vacuumable world files found");
    }
    for r in reports {
        println!("{}", voxide_tools::save::format_vacuum_report(&r));
    }
}
