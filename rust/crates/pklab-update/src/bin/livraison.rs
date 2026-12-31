use pklab_update::install::MIN_EXE_SIZE;
use pklab_update::mac::{inspect, MAC_NAME};
use pklab_update::payload::{pack, LOADER, RESOURCES};
use pklab_update::release::{check_online, make_update, online_release, resource_files, Checker};
use pklab_update::updater::Source;
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "Usage :
  pklab-livraison exe <exe nu> <WebView2Loader.dll> <dossier pkmn> <version> <sortie>
  pklab-livraison ressources <dossier pkmn> <dossier de sortie>
  pklab-livraison maj <dossier pkmn> <version de l'exe> <version> <sortie>
  pklab-livraison verifier <dossier> <version> [notes.txt] [--online]
  pklab-livraison mac <paquet.zip> <version>";

fn read(path: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|error| format!("{path} : {error}"))
}

fn write(path: &str, data: &[u8]) -> Result<(), String> {
    std::fs::write(path, data).map_err(|error| format!("{path} : {error}"))?;
    println!("{path} : {} octets", data.len());
    Ok(())
}

fn run(args: &[&str]) -> Result<bool, String> {
    match args {
        ["exe", stub, loader, root, version, out] => {
            let mut items = vec![(LOADER.to_string(), read(loader)?)];
            let mut names = resource_files(Path::new(root)).map_err(|error| error.to_string())?;
            names.push("app/assets/app_icon.ico".to_string());
            for name in names {
                let data = read(&format!("{root}/{name}"))?;
                items.push((format!("{RESOURCES}/{name}"), data));
            }
            let packed = pack(&read(stub)?, version, &items).map_err(|error| error.to_string())?;
            write(out, &packed)?;
            Ok(true)
        }
        ["ressources", root, out] => {
            let names = resource_files(Path::new(root)).map_err(|error| error.to_string())?;
            for name in &names {
                let to = Path::new(out).join(name);
                let folder = to.parent().unwrap_or(Path::new(out));
                std::fs::create_dir_all(folder)
                    .and_then(|()| std::fs::copy(Path::new(root).join(name), &to))
                    .map_err(|error| format!("{} : {error}", to.display()))?;
            }
            println!("{out} : {} fichiers", names.len());
            Ok(true)
        }
        ["mac", package, version] => {
            inspect(Path::new(package), version)
                .map_err(|reason| format!("{package} : {reason}"))?;
            let size = Path::new(package).metadata().map_or(0, |data| data.len());
            if Path::new(package).ends_with(MAC_NAME) && size < MIN_EXE_SIZE {
                return Err(format!("{package} : trop petit ({size} octets)"));
            }
            println!("{package} : accepté par la mise à jour");
            Ok(true)
        }
        ["maj", root, app, version, out] => {
            write(out, &make_update(Path::new(root), app, version)?)?;
            Ok(true)
        }
        ["verifier", folder, version, rest @ ..] => {
            let folder = Path::new(folder);
            let notes = rest.iter().find(|arg| **arg != "--online");
            let notes = notes.map(|path| read(path)).transpose()?;
            let notes = notes.map(|notes| String::from_utf8_lossy(&notes).into_owned());
            let (mut errors, warnings) =
                Checker::default().folder(folder, version, notes.as_deref());
            if rest.contains(&"--online") {
                errors.extend(check_online(
                    folder,
                    version,
                    &online_release(&Source::default())?,
                ));
            }
            for warning in warnings {
                println!("ATTENTION {warning}");
            }
            for error in &errors {
                println!("ERREUR {error}");
            }
            if errors.is_empty() {
                println!("RELEASE OK");
            } else {
                println!("RELEASE REFUSÉE ({} erreur(s))", errors.len());
            }
            Ok(errors.is_empty())
        }
        _ => Err(USAGE.to_string()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
