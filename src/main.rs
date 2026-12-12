fn main() {
    if let Err(err) = mindmap::cli::run() {
        eprintln!("mindmap: {err}");
        std::process::exit(1);
    }
}
