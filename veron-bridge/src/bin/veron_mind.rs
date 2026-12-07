use clap::Parser;
use std::path::PathBuf;
use veron_bridge::config::BridgeConfig;
use veron_bridge::mind::{run_mind_command, MindCommand};

#[derive(Parser)]
#[command(
    name = "veron-mind",
    version,
    about = "Cross-session markdown memory CLI for veron-bridge"
)]
struct Cli {
    /// Optional path to .env file
    #[arg(long, global = true)]
    env: Option<PathBuf>,

    #[command(subcommand)]
    command: MindCommand,
}

fn main() {
    let cli = Cli::parse();
    let cfg = BridgeConfig::load(cli.env.as_deref());
    let store = cfg.mind_store();

    let exit_code = match run_mind_command(cli.command, &store) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {}", err);
            1
        }
    };
    std::process::exit(exit_code);
}
