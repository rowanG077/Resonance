fn main() -> std::process::ExitCode {
    match resonance_script::run(std::env::args().skip(1), &[], &mut std::io::stdout().lock()) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}
