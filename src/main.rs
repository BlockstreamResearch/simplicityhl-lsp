use clap::{Arg, ArgAction, ArgGroup, ArgMatches, Args, Command, Error, FromArgMatches, Parser};

const BIN_NAME: &str = "simplicityhl-lsp";

#[derive(Debug, Parser)]
#[command(
    name = BIN_NAME,
    about = "SimplicityHL language server for editor diagnostics, completions, and code navigation."
)]
struct Cli {
    #[arg(short = 'V', long)]
    version: bool,

    #[command(flatten)]
    transport: TransportKind,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum TransportKind {
    #[default]
    Stdio,
}

impl TransportKind {
    const GROUP_ID: &str = "transport";
    const STDIO_ID: &str = "stdio";
}

impl Args for TransportKind {
    fn augment_args(cmd: Command) -> Command {
        cmd.args([Arg::new(Self::STDIO_ID)
            .long(Self::STDIO_ID)
            .help("Communicate over standard input and output (default)")
            .action(ArgAction::SetTrue)])
            .group(ArgGroup::new(Self::GROUP_ID).args([Self::STDIO_ID]))
    }

    fn augment_args_for_update(cmd: Command) -> Command {
        Self::augment_args(cmd)
    }
}

impl FromArgMatches for TransportKind {
    fn from_arg_matches(matches: &ArgMatches) -> Result<Self, Error> {
        if matches.get_flag(Self::STDIO_ID) {
            return Ok(Self::Stdio);
        }
        Ok(Self::default())
    }

    fn update_from_arg_matches(&mut self, matches: &ArgMatches) -> Result<(), Error> {
        *self = Self::from_arg_matches(matches)?;
        Ok(())
    }
}

fn version() -> String {
    let version_number = option_env!("CARGO_PKG_VERSION").unwrap_or("unknown");
    let commit_info = include_str!(concat!(env!("OUT_DIR"), "/commit-info.txt"));

    if commit_info.is_empty() {
        format!("{BIN_NAME} {version_number}")
    } else {
        format!("{BIN_NAME} {version_number} ({commit_info})")
    }
}

#[tokio::main]
async fn main() {
    env_logger::init();

    let cli = Cli::parse();

    if cli.version {
        println!("{}", version());
        return;
    }

    match cli.transport {
        TransportKind::Stdio => simplicityhl_lsp::run_stdio().await,
    }
}
