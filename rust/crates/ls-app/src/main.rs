//! Client `LeagueStats` : `leaguestats [--db <fichier.db>] [--crawl <fichier.db>] [--check]`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

use clap::Parser;
use ls_app::Cli;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = if cli.check {
        ls_app::check_and_report(cli.db)
    } else {
        ls_app::run(cli)
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // La console d'abord : sans base ouvrable, il n'y a pas encore de journal.
            eprintln!("[ERREUR] {error:#}");
            tracing::error!("[ERREUR] {error:#}");
            ExitCode::FAILURE
        }
    }
}
