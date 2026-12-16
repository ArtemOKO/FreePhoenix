use std::process::ExitCode;

/// Ends the process once the interface has shut down.
///
/// On Linux this skips the C library's exit handlers. GPUI 0.3.0 keeps a
/// short-lived `wgpu-atlas-reclaim` thread that nobody joins. If it releases
/// the GPU device while the main thread runs the NVIDIA driver's exit
/// handlers, the process crashes with SIGSEGV (seen in about 1 of 12 runs that
/// quit right after the first frame).
///
/// Nothing else is cleaned up here: flush files and logs before the call.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
pub fn exit_without_handlers(success: bool) -> ExitCode {
    use std::io::Write;

    // Nobody is left to report a failed flush to.
    let _ = std::io::stdout().flush();
    // SAFETY: `_exit` takes a plain value, has no preconditions and never
    // returns.
    unsafe { libc::_exit(if success { 0 } else { 1 }) }
}

/// Returns the code for a normal exit: the crash is specific to Linux.
#[cfg(not(target_os = "linux"))]
pub fn exit_without_handlers(success: bool) -> ExitCode {
    if success {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
