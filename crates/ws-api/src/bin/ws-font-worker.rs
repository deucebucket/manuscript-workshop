//! The font-check worker on its own: reads a font on stdin, checks it under hard limits and prints
//! the verdict (see `ws_api::fontguard`). `ws font-check-worker` is the same program inside `ws`;
//! this one exists so the library's tests can run the real worker.
fn main() {
    std::process::exit(ws_api::fontguard::worker_main(None));
}
