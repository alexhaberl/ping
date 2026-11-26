//! pingtool-cli - headless front end of pingtool.

use clap::Parser;

/// Monitor many hosts with ICMP echo, without a GUI.
#[derive(Parser)]
#[command(name = "pingtool-cli", version)]
struct Cli {}

fn main() {
    Cli::parse();
    println!("pingtool-cli {}", env!("CARGO_PKG_VERSION"));
}
