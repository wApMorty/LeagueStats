//! Client `LeagueStats` : `leaguestats [--db <fichier.db>] [--crawl <fichier.db>]`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

use clap::Parser;
use ls_app::Cli;

fn main() -> ExitCode {
    match ls_app::run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // La console d'abord : sans base ouvrable, il n'y a pas encore de journal.
            eprintln!("[ERREUR] {error:#}");
            tracing::error!("[ERREUR] {error:#}");
            ExitCode::FAILURE
        }
    }
}
