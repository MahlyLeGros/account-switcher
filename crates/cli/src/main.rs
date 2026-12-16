use anyhow::Result;
use clap::{Parser, Subcommand};
use switcher_core::{all_providers, Store};

/// Gère les profils locaux des cinq launchers pris en charge.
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
    Save {
        launcher: String,
        name: String,
        /// Confirmer explicitement le remplacement d'une sauvegarde existante.
        #[arg(long)]
        replace: bool,
    },
    /// Crée un diagnostic local agrégé, sans noms de profils.
    Diagnose,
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
        Command::Diagnose => println!("Diagnostic créé dans {}", store.diagnose()?.display()),
        Command::Save {
            launcher,
            name,
            replace,
        } => {
            let p = Store::provider(&launcher)?;
            if replace {
                store.replace_current(p.as_ref(), &name)?;
            } else {
                store.save_current(p.as_ref(), &name)?;
            }
            println!("Profil « {name} » sauvegardé pour {launcher}.");
        }
        Command::Switch { launcher, name } => {
            store.switch_to(Store::provider(&launcher)?.as_ref(), &name)?;
            println!("Profil « {name} » sélectionné pour {launcher}. Vérifie la connexion dans le launcher.");
        }
        Command::Delete { launcher, name } => {
            let provider = Store::provider(&launcher)?;
            store.delete(provider.id(), &name)?;
            println!("Profil « {name} » supprimé.");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replacing_requires_an_explicit_flag() {
        for replace in [false, true] {
            let mut args = vec!["switcher", "save", "epic", "Simulation"];
            if replace {
                args.push("--replace");
            }
            let cli = Cli::try_parse_from(args).unwrap();
            assert!(matches!(cli.command,Command::Save{replace:actual,..} if actual==replace));
        }
    }
}
