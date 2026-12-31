use crate::disk::suffixed;
use crate::install::{read_object, Install};
use pklab_data::pyjson::dumps;
use serde_json::{json, Value};
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const GUARD_FILE: &str = "maj_garde.json";
pub const OK_FILE: &str = "maj_ok";
pub const REJECT_FILE: &str = "maj_rejet.json";
pub const GUARD_WAIT: f64 = 180.0;
pub const GUARD_STALE: f64 = 600.0;
const PARENT_WAIT: Duration = Duration::from_secs(30);

#[derive(Debug, PartialEq)]
pub enum Mode {
    Guard { parent: u32, version: String },
    Refused,
    Start { wait: Option<u32> },
}

impl Mode {
    pub fn read(args: &[String]) -> Self {
        let after = |name: &str| {
            let at = args.iter().position(|arg| arg == name)?;
            Some(&args[at + 1..])
        };
        let number = |text: &String| {
            let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
            digits.then(|| text.parse().ok()).flatten()
        };
        if let Some(rest) = after("--update-guard") {
            return match (rest.first().and_then(number), rest.get(1)) {
                (Some(parent), Some(version)) => Self::Guard {
                    parent,
                    version: version.clone(),
                },
                _ => Self::Refused,
            };
        }
        Self::Start {
            wait: after("--wait-pid").and_then(|rest| rest.first().and_then(number)),
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(OsString, OsString)>,
}

impl Launch {
    pub fn spawn(&self) -> io::Result<Child> {
        let mut command = Command::new(&self.program);
        command
            .args(&self.args)
            .env_clear()
            .envs(self.env.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        detach(&mut command);
        command.spawn()
    }
}

#[cfg(windows)]
fn detach(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const DETACHED_NEW_GROUP: u32 = 0x208;
    command.creation_flags(DETACHED_NEW_GROUP);
}

#[cfg(not(windows))]
fn detach(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    command.process_group(0);
}

#[cfg(windows)]
pub fn wait_pid(pid: u32) {
    use winsafe::{co::PROCESS, HPROCESS};
    if let Ok(process) = HPROCESS::OpenProcess(PROCESS::SYNCHRONIZE, false, pid) {
        let _ = process.WaitForSingleObject(Some(PARENT_WAIT.as_millis() as u32));
    }
}

#[cfg(unix)]
fn running(pid: u32) -> bool {
    use rustix::process::{test_kill_process, Pid};
    let Some(pid) = i32::try_from(pid).ok().and_then(Pid::from_raw) else {
        return false;
    };
    test_kill_process(pid) != Err(rustix::io::Errno::SRCH)
}

#[cfg(unix)]
pub fn wait_pid(pid: u32) {
    let end = std::time::Instant::now() + PARENT_WAIT;
    while std::time::Instant::now() < end && running(pid) {
        std::thread::sleep(Duration::from_millis(200));
    }
}

pub fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |time| time.as_secs_f64())
}

pub trait Runner {
    fn launch(&mut self, launch: &Launch) -> io::Result<()>;
    fn poll(&mut self) -> Option<i32>;
    fn kill(&mut self);
    fn sleep(&mut self, time: Duration);
    fn clock(&mut self) -> f64;
    fn wait_pid(&mut self, pid: u32);
}

#[derive(Default)]
pub struct System {
    child: Option<Child>,
}

impl Runner for System {
    fn launch(&mut self, launch: &Launch) -> io::Result<()> {
        self.child = Some(launch.spawn()?);
        Ok(())
    }

    fn poll(&mut self) -> Option<i32> {
        match self.child.as_mut()?.try_wait() {
            Ok(status) => status.map(|status| status.code().unwrap_or(-1)),
            Err(_) => Some(-1),
        }
    }

    fn kill(&mut self) {
        let Some(child) = &mut self.child else {
            return;
        };
        let pid = child.id().to_string();
        let stop = |program: &str, args: &[&str]| {
            let mut command = Command::new(program);
            command.args(args).stdin(Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                const NO_WINDOW: u32 = 0x0800_0000;
                command.creation_flags(NO_WINDOW);
            }
            let _ = command.output();
        };
        if cfg!(windows) {
            stop("taskkill", &["/T", "/F", "/PID", &pid]);
        } else {
            let group = format!("-{pid}");
            stop("kill", &["-TERM", "--", &group]);
            for _ in 0..30 {
                if !matches!(child.try_wait(), Ok(None)) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            stop("kill", &["-KILL", "--", &group]);
        }
        let _ = child.kill();
        let _ = child.wait();
    }

    fn sleep(&mut self, time: Duration) {
        std::thread::sleep(time);
    }

    fn clock(&mut self) -> f64 {
        now()
    }

    fn wait_pid(&mut self, pid: u32) {
        wait_pid(pid);
    }
}

fn starts(name: &OsStr, prefix: &str) -> bool {
    name.as_encoded_bytes().starts_with(prefix.as_bytes())
}

impl Install {
    pub fn guard_active(&self) -> bool {
        read_object(&self.file(GUARD_FILE))
            .and_then(|record| record.get("t").and_then(Value::as_f64))
            .is_some_and(|start| (0.0..GUARD_STALE).contains(&(now() - start)))
    }

    pub fn rejected_version(&self) -> String {
        read_object(&self.file(REJECT_FILE))
            .and_then(|record| record.get("version")?.as_str().map(str::to_string))
            .unwrap_or_default()
    }

    fn record(&self, name: &str, value: &Value) -> io::Result<()> {
        self.disk
            .replace_with(&self.file(name), dumps(value).as_bytes())
    }

    pub fn reject_version(&self, version: &str) {
        let _ = self.record(REJECT_FILE, &json!({"version": version}));
    }

    pub fn confirm_started(&self) -> bool {
        self.guard_active() && std::fs::write(self.file(OK_FILE), "1").is_ok()
    }

    pub fn cleanup_after_guard(&self, sleep: &mut dyn FnMut(Duration)) {
        for _ in 0..60 {
            if !self.file(GUARD_FILE).exists() {
                break;
            }
            sleep(Duration::from_millis(500));
        }
        self.cleanup_old_exe(sleep);
    }

    pub fn launch_env(
        &self,
        env: impl IntoIterator<Item = (OsString, OsString)>,
    ) -> Vec<(OsString, OsString)> {
        const APPIMAGE: [&str; 5] = ["PKLAB_RES_DIR", "APPIMAGE", "APPDIR", "ARGV0", "OWD"];
        let mut env: Vec<_> = env
            .into_iter()
            .filter(|(name, _)| {
                name != "PKLAB_BASE_DIR"
                    && !starts(name, "_PYI")
                    && !starts(name, "_MEIPASS")
                    && !(self.appimage && APPIMAGE.iter().any(|dropped| name == dropped))
            })
            .collect();
        if !self.appimage {
            env.retain(|(name, _)| name != "PYINSTALLER_RESET_ENVIRONMENT");
            env.push(("PYINSTALLER_RESET_ENVIRONMENT".into(), "1".into()));
        }
        env
    }

    fn launch(&self, program: &Path, args: Vec<String>) -> Launch {
        Launch {
            program: program.to_path_buf(),
            args,
            env: self.launch_env(std::env::vars_os()),
        }
    }

    pub fn guard_command(&self, version: &str) -> Launch {
        let args = vec![
            "--update-guard".to_string(),
            std::process::id().to_string(),
            version.to_string(),
        ];
        self.launch(&suffixed(&self.exe, ".old"), args)
    }

    pub fn restart_command(&self) -> Launch {
        let args = vec!["--wait-pid".to_string(), std::process::id().to_string()];
        self.launch(&self.exe, args)
    }

    fn put_back(&self, old: &Path, exe: &Path) -> io::Result<()> {
        if self.disk.rename(old, exe).is_ok() {
            return Ok(());
        }
        let bad = suffixed(exe, ".bad");
        self.disk.rename(exe, &bad)?;
        self.disk.rename(old, exe).or_else(|error| {
            self.disk.rename(&bad, exe)?;
            Err(error)
        })
    }

    pub fn run_guard(&self, parent: u32, version: &str, runner: &mut dyn Runner) {
        let old = &self.exe;
        let name = old.as_os_str().to_string_lossy();
        let Some(exe) = name.strip_suffix(".old").map(PathBuf::from) else {
            return;
        };
        runner.wait_pid(parent);
        let start = self.launch(&exe, Vec::new());
        let guarded = self
            .record(GUARD_FILE, &json!({"t": now(), "version": version}))
            .is_ok();
        let clear = |name: &str| {
            let _ = self.disk.remove(&self.file(name));
        };
        clear(OK_FILE);
        let launched = runner.launch(&start).is_ok();
        let end = runner.clock() + GUARD_WAIT;
        let mut good = launched && !guarded;
        while launched && guarded && runner.clock() < end {
            if self.file(OK_FILE).exists() {
                good = true;
                break;
            }
            if let Some(code) = runner.poll() {
                good = code == 0;
                break;
            }
            runner.sleep(Duration::from_secs(1));
        }
        if !good {
            if launched {
                runner.kill();
            }
            let mut tries = 0;
            while self.put_back(old, &exe).is_err() {
                tries += 1;
                if tries == 20 {
                    clear(GUARD_FILE);
                    return;
                }
                runner.sleep(Duration::from_millis(500));
            }
            self.reject_version(version);
            let _ = self.disk.remove(&suffixed(&exe, ".bad"));
        }
        clear(GUARD_FILE);
        clear(OK_FILE);
        if !good {
            let _ = runner.launch(&start);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn waits_for_a_live_child_without_procfs() {
        let mut child = Command::new("/bin/sleep").arg("1").spawn().unwrap();
        let pid = child.id();
        assert!(running(pid));
        let reaper = std::thread::spawn(move || child.wait().unwrap());
        wait_pid(pid);
        assert!(reaper.is_finished() || !running(pid));
        assert!(reaper.join().unwrap().success());
        assert!(!running(0));
        assert!(!running(u32::MAX));
    }

    #[test]
    fn arguments_choose_the_mode() {
        let read = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
            Mode::read(&args)
        };
        let guard = Mode::Guard {
            parent: 42,
            version: "1.0.8".into(),
        };
        assert_eq!(read(&["exe", "--update-guard", "42", "1.0.8"]), guard);
        for args in [&["--update-guard"][..], &["--update-guard", "x", "1"]] {
            assert_eq!(read(args), Mode::Refused);
        }
        assert_eq!(read(&["--wait-pid", "7"]), Mode::Start { wait: Some(7) });
        for args in [&[][..], &["--wait-pid"], &["--wait-pid", "-7"]] {
            assert_eq!(read(args), Mode::Start { wait: None });
        }
    }
}
