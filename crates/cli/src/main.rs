use anyhow::Result;
use clap::{Parser, Subcommand};
use switcher_core::{all_providers, Store};

/// Bascule entre plusieurs comptes Epic Games et Riot Games.
#[derive(Parser)]
#[command(name = "switcher", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Liste les profils sauvegardés.
    List,
    /// Sauvegarde le compte actuellement connecté sous un nom.
    Save { launcher: String, name: String },
    /// Bascule vers un profil sauvegardé (ferme puis relance le launcher).
    Switch { launcher: String, name: String },
    /// Supprime un profil sauvegardé.
    Delete { launcher: String, name: String },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let store = Store::open_default()?;
    match cli.command {
        Command::List => {
            for p in all_providers() {
                println!("{} ({})", p.display_name(), p.id());
                for name in store.list(p.id())? {
                    println!("  - {name}");
                }
            }
        }
        Command::Save { launcher, name } => {
            store.save_current(Store::provider(&launcher)?.as_ref(), &name)?;
            println!("Profil « {name} » sauvegardé pour {launcher}.");
        }
        Command::Switch { launcher, name } => {
            store.switch_to(Store::provider(&launcher)?.as_ref(), &name)?;
            println!("Bascule vers « {name} » sur {launcher}.");
        }
        Command::Delete { launcher, name } => {
            store.delete(&launcher, &name)?;
            println!("Profil « {name} » supprimé.");
        }
    }
    Ok(())
}
