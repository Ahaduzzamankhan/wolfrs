use std::io::{self, IsTerminal};

fn main() -> std::process::ExitCode {
    let mut stdout = io::stdout().lock();
    let stderr_handle = io::stderr();
    let stderr_is_terminal = stderr_handle.is_terminal();
    let mut stderr = stderr_handle.lock();

    let code = wolfrs_cli::run(
        std::env::args_os(),
        &mut stdout,
        &mut stderr,
        stderr_is_terminal,
    );
    std::process::ExitCode::from(code)
}
