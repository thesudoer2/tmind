fn main() {
    if let Err(err) = tmind::cli::run() {
        eprintln!("tmind: {err}");
        std::process::exit(1);
    }
}
