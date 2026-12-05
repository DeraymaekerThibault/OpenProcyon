//! `openprocyon-relay [--config <file>]`: runs the relay until stopped (relay/README.md, docs/relay-server.md).
use openprocyon_relay::{Config, Relay};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cfg = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        [] => Ok(Config::default()),
        ["--config", path] => Config::load(std::path::Path::new(path)),
        ["--version"] => {
            println!("openprocyon-relay {} (relay protocol {})", env!("CARGO_PKG_VERSION"), openprocyon_relay::VERSION);
            return ExitCode::SUCCESS;
        }
        _ => {
            eprintln!("usage: openprocyon-relay [--config <file>] | --version");
            return ExitCode::from(2);
        }
    };
    let cfg = match cfg {
        Ok(cfg) => cfg,
        Err(e) => {
            eprintln!("openprocyon-relay: {e}");
            return ExitCode::from(2);
        }
    };
    match Relay::start(cfg) {
        Ok(relay) => {
            eprintln!("openprocyon-relay: listening on {}", relay.local_addr());
            loop {
                std::thread::park();
            }
        }
        Err(e) => {
            eprintln!("openprocyon-relay: {e}");
            ExitCode::FAILURE
        }
    }
}
