use super::code::ips;
use super::disk::Disk;
use super::romfs::RomFs;
use super::{plan, Azahar, Plan};
use crate::error::{refuse, Res, RomError};
use crate::report::{self, Summary};
use crate::run::Resources;
use crate::system::{free_space, no_room, require_room};
use serde_json::Value;
use std::fs::{self, OpenOptions};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

#[cfg(windows)]
#[allow(clippy::permissions_set_readonly_false)]
pub fn copy(src: &Path, to: &Path) -> Res<()> {
    fs::copy(src, to)?;
    let mut rights = fs::metadata(to)?.permissions();
    if rights.readonly() {
        rights.set_readonly(false);
        fs::set_permissions(to, rights)?;
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn copy(src: &Path, to: &Path) -> Res<()> {
    std::io::copy(&mut fs::File::open(src)?, &mut fs::File::create(to)?)?;
    Ok(())
}
fn create(disk: &Disk, src: &Path, near: &Path) -> Res<()> {
    copy(src, near)?;
    let mut file = OpenOptions::new().read(true).write(true).open(near)?;
    disk.apply(&mut file)?;
    drop(file);
    let made = Disk::open(near)?;
    RomFs::open(&made)?;
    if !disk.same_as(&made)? {
        return refuse("Vérification de la ROM créée échouée");
    }
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> Res<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let (old, new) = (entry.path(), to.join(entry.file_name()));
        if entry.file_type()?.is_dir() {
            copy_tree(&old, &new)?;
        } else {
            fs::copy(old, new)?;
        }
    }
    Ok(())
}

pub fn write_rom(disk: &Disk, src: &Path, path: &Path) -> Res<()> {
    let near = report::with_suffix(path, &format!(".{}.tmp", std::process::id()));
    let size = fs::metadata(src)?.len();
    let folder = std::path::absolute(path)?;
    require_room(free_space(folder.parent().unwrap_or(&folder))?, size)?;
    let made = create(disk, src, &near).and_then(|()| Ok(fs::rename(&near, path)?));
    made.map_err(|error| {
        let _ = fs::remove_file(&near);
        match error {
            RomError::Io(e) if e.kind() == ErrorKind::StorageFull => no_room(size),
            other => other,
        }
    })
}

fn save(plan: Plan, src: &Path, wanted: Option<&Path>) -> Res<(PathBuf, PathBuf, Summary)> {
    let out = plan.out;
    let numbered = plan.cart.family.is_gen6();
    let path = report::out_path(src, wanted, out.label, out.summary.seed, numbered)?;
    write_rom(&plan.cart.disk, src, &path)?;
    let (from, to) = (
        report::with_suffix(src, ".exefsdir"),
        report::with_suffix(&path, ".exefsdir"),
    );
    if from.is_dir() {
        copy_tree(&from, &to)?;
    }
    if !plan.ips.is_empty() {
        let old = fs::read(from.join("code.ips")).ok();
        fs::create_dir_all(&to)?;
        report::write_file(&to.join("code.ips"), &ips(old.as_deref(), &plan.ips)?)?;
    }
    let text = report::write_sides(&path, src, out.fiche, out.report)?;
    Ok((path, text, out.summary))
}

pub fn randomize(
    res: &Resources,
    src: &Path,
    options: &Value,
    wanted: Option<&Path>,
    fiche: Option<Value>,
    azahar: &Azahar,
) -> Res<(PathBuf, PathBuf, Summary)> {
    let made = plan(res, src, Disk::open(src)?, options, fiche, azahar)?;
    save(made, src, wanted)
}
