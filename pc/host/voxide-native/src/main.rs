fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let prog = std::env::args().next().unwrap_or_else(|| "voxide-native".into());
    voxide_native::run_cli(&args, &prog);
}
