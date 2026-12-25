use pklab_app::desktop::{Ask, Desktop};
use pklab_app::live::NoGame;
use pklab_app::paths::Paths;
use pklab_app::{server, App};
use pklab_net::client::{SocialClient, Transport};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Mute(PathBuf);

impl Mute {
    fn note(&self, line: &str) {
        let log = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.0.join("bureau.log"));
        if let Ok(mut log) = log {
            let _ = writeln!(log, "{line}");
        }
    }

    fn chosen(&self, kind: &str, ask: &Ask) -> Option<String> {
        let folder = ask.folder.as_ref().map(|path| path.to_string_lossy());
        let folder = folder.unwrap_or_default().replace('\\', "/");
        let kinds: Vec<String> = ask
            .kinds
            .iter()
            .map(|(name, exts)| format!("{name}<{}>", exts.join(";")))
            .collect();
        let name = ask.name.as_deref().unwrap_or_default();
        self.note(&format!("{kind}|{folder}|{name}|{}", kinds.join("|")));
        let path = fs::read_to_string(self.0.join("dialogue.txt")).ok()?;
        (!path.is_empty()).then_some(path)
    }
}

impl Desktop for Mute {
    fn has_window(&self) -> bool {
        self.0.join("fenetre.txt").is_file()
    }

    fn open_file(&self, ask: Ask) -> Option<String> {
        self.has_window().then(|| self.chosen("open", &ask))?
    }

    fn save_file(&self, ask: Ask) -> Option<String> {
        self.has_window().then(|| self.chosen("save", &ask))?
    }

    fn notify(&self, _title: &str, _body: &str) -> bool {
        false
    }

    fn reveal(&self, path: &str) -> io::Result<bool> {
        self.note(&format!("reveal|{path}"));
        Ok(true)
    }

    fn open(&self, path: &str) -> io::Result<()> {
        self.note(&format!("file|{path}"));
        Ok(())
    }

    fn browse(&self, url: &str) {
        self.note(&format!("web|{url}"));
    }

    fn trash(&self, paths: &[String]) -> bool {
        for path in paths {
            self.note(&format!("trash|{path}"));
            let path = Path::new(path);
            let _ = if path.is_dir() {
                fs::remove_dir_all(path)
            } else {
                fs::remove_file(path)
            };
        }
        true
    }

    fn emulators_running(&self) -> bool {
        self.0.join("emulateur.txt").is_file()
    }
}

struct Offline;

impl Transport for Offline {
    fn post(&self, _relay: &str, _token: &str, _body: &str) -> io::Result<Vec<u8>> {
        Err(io::ErrorKind::NotConnected.into())
    }
}

#[tokio::main]
async fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [base, res, port] = args.as_slice() else {
        return Err(io::Error::other("serveur <base> <ressources> <port>"));
    };
    let port = port.parse().map_err(io::Error::other)?;
    if port == pklab_app::paths::DEFAULT_PORT {
        return Err(io::Error::other("port interdit"));
    }
    let paths = Paths::new(Path::new(base), Path::new(res), port, true)?;
    let desktop = Mute(PathBuf::from(base).join("..").join("bureau"));
    let profile = paths.file("profil.json");
    let social = SocialClient::with(&paths.res, profile, Box::new(Offline));
    let app = Arc::new(App::new(paths, Box::new(NoGame), Box::new(desktop), social));
    let listener = server::bind(port)?;
    app.index.start(false);
    println!("pret {port}");
    server::serve(app, listener).await
}
