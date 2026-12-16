/// Lets a Windows GUI program print to the terminal it was started from.
///
/// The release build uses the `windows` subsystem, which starts without a
/// console, so `freephoenix --version` would print nothing. Redirected output
/// already works and is left alone. Does nothing on other systems.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn attach_parent_console() {
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
    };

    // SAFETY: both functions take plain values and have no memory
    // preconditions. AttachConsole fails harmlessly without a parent console.
    unsafe {
        if GetStdHandle(STD_OUTPUT_HANDLE).is_null() {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

/// Does nothing: only Windows separates GUI and console programs.
#[cfg(not(windows))]
pub fn attach_parent_console() {}
