use std::ffi::OsString;

fn main() {
    let args: Vec<OsString> = std::env::args_os().collect();
    refract_cli::init_logging(&args);
    let cancel = refract_core::CancelToken::new();
    let c2 = cancel.clone();
    let _ = ctrlc::set_handler(move || c2.cancel());
    let engine = refract_backends::engine();
    let code = refract_cli::run(args, &engine, &cancel);
    let code = if cancel.is_cancelled() { 130 } else { code };
    std::process::exit(code);
}
