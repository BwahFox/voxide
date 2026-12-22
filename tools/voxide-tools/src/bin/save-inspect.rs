//! Inspect VoXide world saves on a raw PS1 memory-card image (`.mcd`/`.mcr`).
//!
//! Usage: `save-inspect <card.mcd> [--world <card-file-name>]`

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(card_path) = args.next() else {
        eprintln!("usage: save-inspect <card.mcd> [--world <file>]");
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
    let image = match std::fs::read(&card_path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("save-inspect: {card_path}: {e}");
            std::process::exit(1);
        }
    };
    match voxide_tools::save::inspect_card(&image, filter.as_deref()) {
        Ok(reports) => {
            if reports.is_empty() {
                println!("no VoXide world files found");
            }
            for r in reports {
                print!("{}", voxide_tools::save::format_report(&r));
            }
        }
        Err(e) => {
            eprintln!("save-inspect: {card_path}: {e}");
            std::process::exit(1);
        }
    }
}
