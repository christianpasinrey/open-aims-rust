use std::process::ExitCode;

// mimalloc handles a server's many small, short-lived allocations across threads faster than the system allocator...
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Stack of the server's and the worker's threads. The longest writes do not fit in the 2 MiB that
/// threads get by default in a debug build, and an overflow ends the whole process.
const THREAD_STACK: &str = "8388608";

fn main() -> ExitCode {
    if std::env::var_os("RUST_MIN_STACK").is_none() {
        // SAFETY: nothing has started a thread yet, so nobody else reads the environment.
        unsafe { std::env::set_var("RUST_MIN_STACK", THREAD_STACK) };
    }
    app::configure().run()
}
