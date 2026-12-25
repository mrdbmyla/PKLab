use crate::app::{held, App};
use crate::crew::Deck;
use crate::paths::Paths;
use crate::py;
use crate::settings::Edits;
use pklab_coop::door::{Bridge, Door, Machine};
use pklab_coop::live_save;
use pklab_live::nds::{BASE, SIZE};
use pklab_live::paths::normal_case;
use pklab_net::client::SocialClient;
use pklab_net::trade::{Console, LiveStory, Trades};
use pklab_net::trade_any::LiveSave;
use pklab_net::trade_files::TradeFiles;
use pklab_play::live::Glance;
use pklab_play::{Link, Model, Scene};
use pklab_wire::error::{Error, Result};
use pklab_wire::value::Dict;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

pub const PENDING: &str = "coop_trade_pending";
pub const SAVE_FIRST: &str =
    "Un échange attend ta sauvegarde. Sauvegarde dans le jeu, puis réessaie.";
const PATIENCE: Duration = Duration::from_secs(5);
const EVERY: Duration = Duration::from_secs(2);
const RESTS: u32 = 5;

#[derive(Clone)]
pub struct Tale {
    pub deck: Arc<Deck>,
    pub rom: PathBuf,
    pub story: Arc<dyn LiveStory>,
}

#[derive(Clone)]
pub struct Table {
    pub save: PathBuf,
    pub run: String,
    pub link: Link,
    pub glance: Glance,
    pub hunting: bool,
    pub tale: Option<Tale>,
}

#[derive(Default)]
pub struct Booth(Mutex<Option<Table>>);

impl Booth {
    pub fn set(&self, table: Option<Table>) {
        *held(&self.0) = table;
    }

    pub fn change(&self, change: impl FnOnce(&mut Table)) {
        if let Some(table) = held(&self.0).as_mut() {
            change(table);
        }
    }

    fn now(&self) -> Option<Table> {
        held(&self.0).clone()
    }
}

struct Ds<'a, 'b> {
    scene: &'a mut Scene<'b>,
    in_battle: bool,
}

fn inside(at: u32, len: usize) -> bool {
    let start = at.checked_sub(BASE).map(|start| start as usize);
    let end = start.and_then(|start| start.checked_add(len));
    end.is_some_and(|end| end <= SIZE)
}

impl Machine for Ds<'_, '_> {
    fn read(&mut self, at: u32, len: usize) -> Option<Vec<u8>> {
        inside(at, len).then(|| self.scene.read(at, len)).flatten()
    }

    fn write(&mut self, at: u32, data: &[u8]) -> bool {
        inside(at, data.len()) && self.scene.write(at, data)
    }

    fn in_battle(&mut self) -> bool {
        self.in_battle
    }
}

impl Table {
    fn door(&self) -> Door {
        let (link, glance) = (self.link.clone(), self.glance.clone());
        Door::over(PATIENCE, move |visit| {
            let glance = glance.clone();
            link.post(move |scene| match scene.model() {
                Model::NintendoDs => {
                    let in_battle = glance.in_battle();
                    visit(&mut Ds { scene, in_battle });
                }
                _ => visit(&mut Bridge(&mut |text| scene.request(text))),
            })
        })
    }

    fn holds(&self, save: &Path) -> bool {
        let key = |path: &Path| normal_case(&py::real(&py::text(path)));
        key(&self.save) == key(save)
    }
}

struct Counter {
    booth: Arc<Booth>,
    paths: Paths,
    edits: Arc<Edits>,
}

impl Console for Counter {
    fn busy(&self, save: &Path) -> bool {
        self.booth.now().is_some_and(|table| table.holds(save))
    }

    fn in_battle(&self) -> bool {
        let table = self.booth.now();
        table.is_some_and(|table| table.glance.in_battle())
    }

    fn hunting(&self, _session: &str) -> bool {
        self.booth.now().is_some_and(|table| table.hunting)
    }

    fn allowed(&self, rom: &Path) -> bool {
        self.paths.in_test_library(&py::text(rom))
    }

    fn save_path(&self, engine: &str, rom: &Path) -> Option<PathBuf> {
        (engine != "azahar").then(|| py::with(py::stem(&py::text(rom)), ".sav"))
    }

    fn edited(&self, save: &Path) {
        self.edits.record(&py::text(save));
    }

    fn story(&self, save: Option<&Path>, session: &str) -> Option<(PathBuf, Arc<dyn LiveStory>)> {
        let table = self.booth.now().filter(|table| !table.link.is_stopped())?;
        let is_its_save = save.is_none_or(|save| table.holds(save));
        let tale = table
            .tale
            .filter(|tale| is_its_save && !tale.deck.is_closed() && tale.deck.session == session)?;
        Some((tale.rom, tale.story))
    }

    fn live(&self, game: &str, disk: &[u8]) -> Result<Option<Box<dyn LiveSave>>> {
        let Some(table) = self.booth.now() else {
            return Ok(None);
        };
        let live = live_save::open(&table.door(), game, table.glance.party_at(), disk)?;
        Ok(live.map(|live| Box::new(live.named(&table.run)) as Box<dyn LiveSave>))
    }
}

pub fn open(
    paths: &Paths,
    social: &Arc<SocialClient>,
    booth: Arc<Booth>,
    edits: Arc<Edits>,
) -> Trades {
    let files = TradeFiles::new(&paths.file("coop-trades"), &paths.res);
    let counter = Counter {
        booth,
        paths: paths.clone(),
        edits,
    };
    let broker = Arc::clone(social);
    Trades::new(broker, Arc::new(counter), files)
}

pub fn menu(app: &App, data: &Dict) -> Result<Dict> {
    let _alone = app.launching();
    app.trades.menu(data)
}

fn is_live(record: &Dict) -> bool {
    record.get("generic").truthy() && record.get("live").truthy()
}

pub fn before_launch(app: &App, save: &Path) -> std::result::Result<(), String> {
    let _alone = app.launching();
    let left = match app.trades.settle(save) {
        Ok(left) => left,
        Err(error) => match app.trades.files.pending(save) {
            Ok(Some(record)) if is_live(&record) => {
                app.log
                    .write(&format!("[Coop] échange en attente : {error}"));
                Some(record)
            }
            _ => return Err(error.to_string()),
        },
    };
    match left {
        Some(record) if !is_live(&record) => Err(PENDING.into()),
        _ => Ok(()),
    }
}

pub fn waiting(app: &App, save: &Path) -> bool {
    let pending = app.trades.files.pending(save);
    pending.map_or(true, |record| record.is_some())
}

fn look(app: &App, booth: &Booth) -> Result<()> {
    let Some(table) = booth.now().filter(|table| !table.hunting) else {
        return Ok(());
    };
    if app.trades.files.pending(&table.save)?.is_none() {
        return Ok(());
    }
    let _alone = app.launching();
    if !booth.now().is_some_and(|table| !table.hunting) {
        return Ok(());
    }
    app.trades.settle(&table.save).map(drop)
}

pub fn watch(app: &Arc<App>) {
    let app: Weak<App> = Arc::downgrade(app);
    let work = move || {
        let mut told = None;
        loop {
            let mut rests = 1;
            let Some(app) = app.upgrade() else {
                return;
            };
            match look(&app, &app.live.booth()) {
                Ok(()) => told = None,
                Err(error) => {
                    rests = RESTS;
                    let error = error.to_string();
                    if told.as_ref() != Some(&error) {
                        app.log.write(&format!("[Coop] échange : {error}"));
                        told = Some(error);
                    }
                }
            }
            drop(app);
            std::thread::sleep(EVERY * rests);
        }
    };
    let _ = std::thread::Builder::new()
        .name("pklab-trades".into())
        .spawn(work);
}

pub fn shown(error: &Error) -> String {
    error.to_string()
}
