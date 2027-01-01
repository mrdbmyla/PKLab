use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub const TRIAL: &str = "--essai-carte-graphique";
const PATIENCE: Duration = Duration::from_secs(20);
static TRIER: OnceLock<PathBuf> = OnceLock::new();
static SURVIVED: OnceLock<bool> = OnceLock::new();

pub fn try_card() -> Result<(), String> {
    zakuro_gpu::SharedDevice::new().map(drop)
}

pub fn tried_by(program: PathBuf) {
    let _ = TRIER.set(program);
}

pub(super) fn survived() -> bool {
    *SURVIVED.get_or_init(|| {
        TRIER.get().is_none_or(|program| {
            let mut command = Command::new(program);
            command.arg(TRIAL);
            survives(&mut command, PATIENCE)
        })
    })
}

fn survives(command: &mut Command, patience: Duration) -> bool {
    let silent = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let Ok(mut trial) = silent.spawn() else {
        return false;
    };
    let end = Instant::now() + patience;
    loop {
        match trial.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = trial.kill();
                let _ = trial.wait();
                return false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trial(name: &str, patience: u64) -> bool {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.args(["--exact", "--ignored"]);
        command.arg(format!("ctr::graphics::tests::{name}"));
        survives(&mut command, Duration::from_secs(patience))
    }

    #[test]
    #[ignore = "run by a_card_is_used_only_if_its_trial_ends_well"]
    fn ends_well() {}

    #[test]
    #[ignore = "run by a_card_is_used_only_if_its_trial_ends_well"]
    fn dies() {
        std::process::abort();
    }

    #[test]
    #[ignore = "run by a_card_is_used_only_if_its_trial_ends_well"]
    fn hangs() {
        std::thread::sleep(Duration::from_secs(60));
    }

    #[test]
    fn a_card_is_used_only_if_its_trial_ends_well() {
        assert!(trial("ends_well", 30));
        assert!(!trial("dies", 30));
        let start = Instant::now();
        assert!(!trial("hangs", 1));
        assert!(start.elapsed() < Duration::from_secs(30));
        assert!(!survives(&mut Command::new("no such program"), PATIENCE));
    }
}
