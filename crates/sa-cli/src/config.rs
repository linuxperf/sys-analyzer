use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(version, about = "Inspect sys-analyzer Agents")]
pub struct Config {
    #[arg(
        long,
        global = true,
        env = "SA_CONTROLLER",
        default_value = "http://127.0.0.1:8080"
    )]
    pub controller: String,

    #[arg(long, global = true)]
    pub json: bool,

    #[command(subcommand)]
    pub target: Target,
}

#[derive(Subcommand)]
pub enum Target {
    #[command(subcommand)]
    Agent(AgentCommand),
}

#[derive(Subcommand)]
pub enum AgentCommand {
    List,
    Get { id: String },
}
