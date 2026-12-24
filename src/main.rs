mod app;
mod pages;
mod pdf;

use std::io::{self, Write};
use std::path::PathBuf;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};

/// Split, reorder and merge PDF files. Run it without arguments to open the window.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Print how many pages a PDF has
    Info {
        /// The PDF file to read
        input: PathBuf,
    },

    /// Keep only some pages, for example 1-3,5
    Split {
        /// The PDF file to read
        input: PathBuf,
        /// The pages to keep, for example 1-3,5,8-
        #[arg(short, long)]
        pages: String,
        /// Where to save the result
        #[arg(short, long)]
        output: PathBuf,
        /// Overwrite the output file if it already exists
        #[arg(long)]
        force: bool,
    },

    /// Put the pages in a new order, for example 3,1,2
    Reorder {
        /// The PDF file to read
        input: PathBuf,
        /// The new order; must list every page exactly once
        #[arg(long)]
        order: String,
        /// Where to save the result
        #[arg(short, long)]
        output: PathBuf,
        /// Overwrite the output file if it already exists
        #[arg(long)]
        force: bool,
    },

    /// Join PDF files in the order given
    Merge {
        /// The PDF files to join, in order; at least two
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Where to save the result
        #[arg(short, long)]
        output: PathBuf,
        /// Overwrite the output file if it already exists
        #[arg(long)]
        force: bool,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        None => app::run(),
        Some(Command::Info { input }) => {
            let count = pdf::page_count(&input)?;
            let word = if count == 1 { "page" } else { "pages" };
            // Not println!, because that panics when the output is closed early.
            writeln!(io::stdout(), "{}: {count} {word}", input.display())?;
            Ok(())
        }
        Some(Command::Split { .. }) => bail!("split is not built yet"),
        Some(Command::Reorder { .. }) => bail!("reorder is not built yet"),
        Some(Command::Merge { inputs, .. }) => {
            if inputs.len() < 2 {
                bail!("merge needs at least two PDF files");
            }
            bail!("merge is not built yet")
        }
    }
}
