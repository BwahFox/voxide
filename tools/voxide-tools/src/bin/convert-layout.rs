//! Pack a readable layout descriptor (`assets/layouts/LAYOUT<n>.txt`) into a
//! frozen binary layout revision (`assets/layouts/LAYOUT<n>.DAT`), or check
//! that an existing `.DAT` still matches its `.txt`.
//!
//! Usage: `convert-layout --src FILE --out FILE [--check]`

use std::fs;
use std::path::PathBuf;

use voxide_tools::layoutfile::{Builder, RecipeRec};

fn fail(msg: &str) -> ! {
    eprintln!("convert-layout: {msg}");
    std::process::exit(1);
}

fn parse_num(tok: &str, what: &str) -> u32 {
    tok.parse::<u32>()
        .unwrap_or_else(|_| fail(&format!("bad {what}: {tok}")))
}

fn inv_kind(name: &str) -> Option<u8> {
    match name {
        "BLOCKS" => Some(0),
        "ITEMS" => Some(1),
        "FOOD" => Some(2),
        "MATERIALS" => Some(3),
        _ => None,
    }
}

fn craft_kind(name: &str) -> Option<u8> {
    match name {
        "BLOCKS" => Some(0),
        "GEAR" => Some(1),
        "ITEMS" => Some(2),
        "FOOD" => Some(3),
        _ => None,
    }
}

fn build(src: &str) -> [u8; voxide_tools::layoutfile::FILE_LEN] {
    let mut id: Option<u8> = None;
    let mut version: Option<u32> = None;
    let mut inv_tabs: Vec<(u8, u8, Vec<u8>)> = Vec::new();
    let mut craft_tabs: Vec<(usize, u8, u8)> = Vec::new();
    let mut furnace: Option<Vec<u8>> = None;
    let mut recipes: Vec<(RecipeRec, String)> = Vec::new();
    let mut line_no = 0usize;

    for raw in src.lines() {
        line_no += 1;
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        match words[0] {
            "version" => {
                if words.len() != 2 {
                    fail(&format!("line {line_no}: version needs one value"));
                }
                version = Some(parse_num(words[1], "version"));
            }
            "id" => {
                if words.len() != 2 {
                    fail(&format!("line {line_no}: id needs one value"));
                }
                let v = parse_num(words[1], "id");
                if v >= voxide_tools::layoutfile::MAX_LAYOUT_ID as u32 {
                    fail(&format!("line {line_no}: id out of range"));
                }
                id = Some(v as u8);
            }
            "inv_tab" => {
                if words.len() < 7 || words[3] != "tile" || words[5] != "items" {
                    fail(&format!("line {line_no}: expected inv_tab <kind> <NAME> tile <n> items <ids...>"));
                }
                let kind = inv_kind(words[2])
                    .unwrap_or_else(|| fail(&format!("line {line_no}: bad tab kind {}", words[2])));
                let tile = parse_num(words[4], "tile");
                if tile > u8::MAX as u32 {
                    fail(&format!("line {line_no}: tile out of range"));
                }
                let mut items = Vec::new();
                for w in &words[6..] {
                    let v = parse_num(w, "item id");
                    if v >= 128 {
                        fail(&format!("line {line_no}: item id {v} out of range"));
                    }
                    items.push(v as u8);
                }
                inv_tabs.push((kind, tile as u8, items));
            }
            "craft_tab" => {
                if words.len() != 5 || words[3] != "tile" {
                    fail(&format!("line {line_no}: expected craft_tab <kind> <NAME> tile <n>"));
                }
                let kind = craft_kind(words[2])
                    .unwrap_or_else(|| fail(&format!("line {line_no}: bad craft tab kind {}", words[2])));
                let tile = parse_num(words[4], "tile");
                if tile > u8::MAX as u32 {
                    fail(&format!("line {line_no}: tile out of range"));
                }
                let idx = craft_tabs.len();
                if idx >= voxide_tools::layoutfile::CRAFT_TAB_COUNT {
                    fail(&format!("line {line_no}: too many craft tabs"));
                }
                craft_tabs.push((idx, kind, tile as u8));
            }
            "furnace" => {
                let mut items = Vec::new();
                for w in &words[1..] {
                    let v = parse_num(w, "furnace item");
                    if v >= 128 {
                        fail(&format!("line {line_no}: furnace item {v} out of range"));
                    }
                    items.push(v as u8);
                }
                if furnace.is_some() {
                    fail(&format!("line {line_no}: duplicate furnace line"));
                }
                furnace = Some(items);
            }
            "recipe" => {
                if words.len() < 10 {
                    fail(&format!("line {line_no}: expected recipe <in1> <q1> <in2> <q2> <n_in> <out> <out_qty> <tab> \"<label>\""));
                }
                let nums: Vec<u32> = words[1..9]
                    .iter()
                    .map(|w| parse_num(w, "recipe field"))
                    .collect();
                if nums[0] >= 128
                    || nums[2] >= 128
                    || nums[4] > 2
                    || nums[5] > 255
                    || nums[7] >= 4
                {
                    fail(&format!("line {line_no}: recipe field out of range"));
                }
                let label_at = line
                    .find('"')
                    .unwrap_or_else(|| fail(&format!("line {line_no}: missing quoted label")));
                let label_end = line[label_at + 1..]
                    .find('"')
                    .map(|x| label_at + 1 + x)
                    .unwrap_or_else(|| fail(&format!("line {line_no}: unterminated label")));
                if line[label_end + 1..].trim() != "" {
                    fail(&format!("line {line_no}: trailing text after label"));
                }
                let label = &line[label_at + 1..label_end];
                if label.len() >= voxide_tools::layoutfile::LABEL_LEN {
                    fail(&format!("line {line_no}: label too long"));
                }
                let rec = RecipeRec {
                    in_item: [nums[0] as u8, nums[2] as u8],
                    in_qty: [nums[1] as u16, nums[3] as u16],
                    n_in: nums[4] as u8,
                    out: nums[5] as u8,
                    out_qty: nums[6] as u16,
                    tab: nums[7] as u8,
                };
                recipes.push((rec, label.to_string()));
            }
            other => fail(&format!("line {line_no}: unknown directive {other}")),
        }
    }
    if version != Some(voxide_tools::layoutfile::FORMAT as u32) {
        fail("missing or unsupported version line");
    }
    let id = id.unwrap_or_else(|| fail("missing id line"));
    let mut b = Builder::new(id).unwrap_or_else(|| fail("bad id"));
    for (kind, tile, items) in inv_tabs {
        if !b.add_tab(kind, tile, &items) {
            fail("could not add inventory tab");
        }
    }
    for (idx, kind, tile) in craft_tabs {
        if !b.set_craft_tab(idx, kind, tile) {
            fail("could not add craft tab");
        }
    }
    let items = furnace.unwrap_or_else(|| fail("missing furnace line"));
    if !b.set_furnace(&items) {
        fail("could not set furnace list");
    }
    for (rec, label) in recipes {
        if !b.add_recipe(&rec, &label) {
            fail("could not add recipe");
        }
    }
    b.finish().unwrap_or_else(|| fail("finished layout failed validation"))
}

fn main() {
    let mut src: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut check = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--src" => {
                src = Some(PathBuf::from(
                    args.next().unwrap_or_else(|| fail("--src needs a path")),
                ))
            }
            "--out" => {
                out = Some(PathBuf::from(
                    args.next().unwrap_or_else(|| fail("--out needs a path")),
                ))
            }
            "--check" => check = true,
            "-h" | "--help" => {
                println!("Usage: convert-layout --src FILE --out FILE [--check]");
                return;
            }
            other => fail(&format!("unknown argument {other}")),
        }
    }
    let src = src.unwrap_or_else(|| fail("--src is required"));
    let out = out.unwrap_or_else(|| fail("--out is required"));
    let text =
        fs::read_to_string(&src).unwrap_or_else(|e| fail(&format!("{}: {e}", src.display())));
    let bytes = build(&text);
    if check {
        let old = fs::read(&out).unwrap_or_else(|e| fail(&format!("{}: {e}", out.display())));
        if old != bytes {
            fail(&format!("{} does not match {}", out.display(), src.display()));
        }
        println!("{}: up to date", out.display());
        return;
    }
    fs::write(&out, bytes).unwrap_or_else(|e| fail(&format!("{}: {e}", out.display())));
    println!(
        "{}: wrote {} layout revision",
        out.display(),
        voxide_tools::layoutfile::id(&bytes).unwrap_or(255)
    );
}
