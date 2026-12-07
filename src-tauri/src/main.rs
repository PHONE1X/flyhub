// Prevents an extra console window on Windows in release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // A closed pipe (`flyhub dock show | head`) is not an error worth a panic
    // message: the output simply stops being wanted.
    unsafe {
        libc_signal(13, 0);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    // `flyhub-engine` is the same binary with one argument: a service, not a
    // window. One binary means one download and one signature.
    let service = args.first().map(|a| a == "--engine").unwrap_or(false);
    if service {
        if let Err(e) = flyhub_lib::engine_entry() {
            eprintln!("[flyhub-engine] fatal: {e}");
            std::process::exit(1);
        }
        return;
    }
    if !args.is_empty() {
        if let Err(e) = flyhub_lib::cli_entry(&args) {
            eprintln!("{e}");
            std::process::exit(2);
        }
        return;
    }
    flyhub_lib::run()
}

#[cfg(unix)]
extern "C" {
    #[link_name = "signal"]
    fn libc_signal(sig: i32, handler: usize) -> usize;
}

#[cfg(not(unix))]
unsafe fn libc_signal(_sig: i32, _handler: usize) -> usize {
    0
}
