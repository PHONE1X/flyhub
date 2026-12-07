// Prevents an extra console window on Windows in release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // A closed pipe (`flyhub dock show | head`) is not an error worth a panic
    // message: the output simply stops being wanted.
    unsafe {
        libc_signal(13, 0);
    }
    // If anything below puts the pad into test mode, these make sure it comes
    // back out even when the process is interrupted: a pad left in test mode
    // stops looking like a controller to Steam until it is unplugged.
    install_exit_guard();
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


/// Put the pad back into XInput on the way out.
///
/// The mode is restored by a `Drop` guard in the normal path; a signal skips
/// destructors, so the same restore is registered as the signal handler. It is
/// safe to run twice.
fn install_exit_guard() {
    #[cfg(unix)]
    unsafe {
        libc_signal(2, on_signal as usize); // SIGINT
        libc_signal(15, on_signal as usize); // SIGTERM
    }
}

#[cfg(unix)]
extern "C" fn on_signal(_sig: i32) {
    flyhub_lib::restore_xinput_now();
    std::process::exit(130);
}
