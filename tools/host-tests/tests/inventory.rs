//! Host test for game/src/inventory.rs: the real slot-inventory stack model
//! added for the Minecraft-style inventory redesign (docs/SLOT-INVENTORY.md).
//! Compiles the self-contained module with `rustc --test` on the host so the
//! stack limits, durability, merge/remove and save-record rules are pinned
//! without booting the PS1 build.

mod common;

#[test]
fn inventory_rs() {
    let root = common::root();
    let scratch = common::Scratch::new("vox-inventory-");
    let file = root.join("game/src/inventory.rs");
    let source = std::fs::read_to_string(&file).expect("inventory.rs");
    let output = common::compile_and_run(
        &scratch,
        &source,
        &["--edition", "2021", "--test"],
        &[],
        &root,
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("test result: ok"));
}
