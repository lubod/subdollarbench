//! The containers behind a verification. Three, so that nothing of the model's
//! runs beside the answers:
//!
//! 1. **build**: the model's `src/` and manifest, copied; it can run code
//!    (macros), so it sees nothing else;
//! 2. **linux**: compiles the test programs and runs them on Linux;
//! 3. **boot**: QEMU with the built kernel.
//!
//! None has a network. A fault of Docker, QEMU or the driver is an
//! [`InfraError`], never the model's.

use super::cases::{Answer, Case, Server};
use crate::sandbox::docker::InfraError;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The largest kernel the harness loads.
const KERNEL_MAX: u64 = 16 << 20;
/// The largest file server.
const SERVER_MAX: u64 = 4 << 20;
/// The harness's own file server: the reference's, with files in it.
const SERVER: &str = include_str!("../../campaigns/sdb-os/reference/servers/files.rs");
/// The harness's own disk driver: the reference's.
const DRIVER: &str = include_str!("../../campaigns/sdb-os/reference/servers/disk.rs");
/// And its screen driver.
const SCREEN: &str = include_str!("../../campaigns/sdb-os/reference/servers/screen.rs");
/// Ticket 18 brings the call that does not wait; before it a server uses `send`.
const ANSWERS: [&str; 2] = ["const ANSWER: usize = 508;", "const ANSWER: usize = 500;"];
const HOLDS_NOTHING: &str = "const FIRST: &[(&str, usize, usize)] = &[];";
/// The largest source file, and the most files, copied from `src/`.
const SOURCE_MAX: u64 = 4 << 20;
const FILES_MAX: usize = 2_000;
const TARGET: &str = "riscv64gc-unknown-none-elf";

/// A temporary folder, removed when the verification ends.
pub struct Lab {
    dir: PathBuf,
    run_id: String,
    cpuset: Vec<String>,
    /// How long one boot may take, instead of `cases::seconds`. Only the proofs
    /// with planted bugs set it: many of those kernels hang.
    pub(super) boot_seconds: Option<u32>,
    pub(super) jobs: usize,
    /// After so many seconds no slow boot gets a second run (R166 F1).
    pub(super) tries_seconds: u32,
}

/// How many programs or boots run at the same time, each on a core of its own.
/// A cell has the eight grading cores to itself, because it holds the grading
/// lock. A proof may use two (DECISIONS #54). The machine's time counts
/// instructions, so other work on the host cannot change a result.
pub(super) fn jobs(proof: bool) -> usize {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    cores.min(if proof { 2 } else { 8 })
}

pub enum Built {
    Kernel,
    /// The model's own failure, in words for the model.
    Failed(String),
}

/// Seconds after which no slow boot gets a second run any more (R166 F1), and for how much
/// longer the last one may take: twice the largest limit of a boot, and starting it.
const TRIES_SECS: u32 = 900;
const LAST_TRY_SECS: u32 = 100;
/// What [`Boot::ended`] says of a boot that these seconds left no time for.
pub(super) const LATE: &str = "late";

/// How one boot went: the serial output and the machine's end.
pub struct Boot {
    pub serial: Vec<u8>,
    pub ended: String,
    /// Where the disk is not what Linux made of its file.
    pub disk: Option<String>,
    /// The first picture that is not Linux's: whose, and what is wrong.
    pub screen: Option<(String, String)>,
}

impl Lab {
    pub fn new(run_id: &str) -> Result<Self, InfraError> {
        let dir = std::env::temp_dir().join(format!("sdb-os-lab-{}-{run_id}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for sub in ["ws", "lib", "programs", "bundles", "disks", "folders"] {
            fs::create_dir_all(dir.join(sub)).map_err(|e| fault("create the lab", e))?;
        }
        let lab = Self {
            dir,
            run_id: run_id.to_string(),
            cpuset: crate::grading::cpuset_args(&crate::grading::fast_cpuset()),
            boot_seconds: None,
            jobs: jobs(cfg!(test)),
            tries_seconds: TRIES_SECS,
        };
        lab.put("drive.py", include_str!("lab/drive.py").as_bytes())?;
        lab.put("screen.py", super::given::SCREEN_PY.as_bytes())?;
        lab.put("lib/lab.rs", super::programs::LAB.as_bytes())?;
        lab.put("lib/talk.rs", super::programs::TALK.as_bytes())?;
        lab.put("lib/hard.rs", super::hard::LIBRARY.as_bytes())?;
        lab.put("prog.ld", super::given::PROG_LD.as_bytes())?;
        lab.put("ws/link.ld", super::given::LINK_LD.as_bytes())?;
        lab.put("ws/prog.ld", super::given::PROG_LD.as_bytes())?;
        Ok(lab)
    }

    #[cfg(test)]
    pub(super) fn dir(&self) -> &Path {
        &self.dir
    }

    fn put(&self, name: &str, bytes: &[u8]) -> Result<(), InfraError> {
        fs::write(self.dir.join(name), bytes).map_err(|e| fault("write into the lab", e))
    }

    /// Run one container; `mount` is `<folder of the lab>:<path inside>`.
    fn container(
        &self,
        role: &str,
        mount: (&Path, &str),
        seconds: u32,
        env: &[(&str, &str)],
        command: &[&str],
    ) -> Result<std::process::Output, InfraError> {
        let name = format!("sdb-os-{role}-{}", self.run_id);
        let _ = Command::new("docker").args(["rm", "-f", &name]).output();
        let mut cmd = Command::new("docker");
        cmd.args(["run", "--rm", "--name", &name, "--label"])
            .arg(format!("sdb.run={}", self.run_id))
            .args(["--label", "sdb.role=os-grader", "--network", "none"])
            .args(["--memory=4g", &format!("--cpus={}.0", self.jobs)])
            .arg("--pids-limit=256")
            .args(crate::sandbox::docker::confinement_args())
            .args(&self.cpuset)
            .arg("-v")
            .arg(format!("{}:{}", mount.0.display(), mount.1));
        for (k, v) in env {
            cmd.arg("-e").arg(format!("{k}={v}"));
        }
        let limit = seconds.to_string();
        let out = cmd
            .args(["--pull=never", super::IMAGE, "timeout", "-k", "5", &limit])
            .args(command)
            .output()
            .map_err(|e| fault("start docker", e))?;
        // 125-127 are Docker's own: no image, no command.
        if matches!(out.status.code(), None | Some(125..=127)) {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(InfraError(format!("the {role} container: {}", err.trim())));
        }
        Ok(out)
    }

    /// Copy the model's sources and build its kernel.
    pub fn build(&self, workdir: &Path) -> Result<Built, InfraError> {
        let ws = self.dir.join("ws");
        // Nothing of an earlier kernel may survive into this build.
        for old in [
            ws.join("src"),
            ws.join("target"),
            ws.join("files.rs"),
            ws.join("files"),
            ws.join("disk.rs"),
            ws.join("disk"),
            ws.join("swap.rs"),
            ws.join("swap"),
            self.dir.join("kernel"),
        ] {
            let gone = if old.is_dir() {
                fs::remove_dir_all(&old)
            } else if old.exists() {
                fs::remove_file(&old)
            } else {
                Ok(())
            };
            gone.map_err(|e| fault("clear the last build", e))?;
        }
        for name in ["Cargo.toml", "Cargo.lock"] {
            match crate::workspace::read_regular(&workdir.join(name), 1 << 20) {
                Some(text) => self.put(&format!("ws/{name}"), text.as_bytes())?,
                None => return Ok(Built::Failed(format!("no {name} at the workspace root"))),
            }
        }
        let mut count = 0;
        if let Err(why) = copy_sources(&workdir.join("src"), &ws.join("src"), &mut count) {
            return Ok(Built::Failed(why));
        }
        open_up(&ws).map_err(|e| fault("open the build folder", e))?;
        let out = self.container(
            "build",
            (&ws, "/build"),
            300,
            &[
                ("RUSTFLAGS", "-Clink-arg=-T/build/link.ld"),
                ("CARGO_TERM_COLOR", "never"),
            ],
            &[
                "cargo",
                "build",
                "--release",
                "--offline",
                "--locked",
                "--target",
                TARGET,
                "--manifest-path",
                "/build/Cargo.toml",
            ],
        )?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Ok(Built::Failed(format!(
                "the kernel does not build:\n{}",
                first_error(&err)
            )));
        }
        let kernel = ws.join("target").join(TARGET).join("release/kernel");
        let is_file = fs::symlink_metadata(&kernel)
            .is_ok_and(|m| m.file_type().is_file() && m.len() <= KERNEL_MAX);
        if !is_file {
            return Ok(Built::Failed(
                "the build made no program named `kernel` (package name in Cargo.toml), or one over 16 MiB".into(),
            ));
        }
        fs::copy(&kernel, self.dir.join("kernel")).map_err(|e| fault("take the kernel", e))?;
        Ok(Built::Kernel)
    }

    /// Build a server of the model's (`files` or `disk`), where only its own
    /// sources are. The program stays for [`Lab::boot`]; `Some` says why there
    /// is none.
    pub fn server(&self, workdir: &Path, name: &str) -> Result<Option<String>, InfraError> {
        let ws = self.dir.join("ws");
        let source = format!("servers/{name}.rs");
        let Some(text) =
            crate::workspace::read_regular(&workdir.join(&source), SOURCE_MAX as usize)
        else {
            return Ok(Some(format!("there is no {source} in the workspace")));
        };
        self.put(&format!("ws/{name}.rs"), text.as_bytes())?;
        open_up(&ws).map_err(|e| fault("open the build folder", e))?;
        let (from, to) = (format!("/build/{name}.rs"), format!("/build/{name}"));
        #[rustfmt::skip]
        let command = [
            "rustc", "--edition", "2021", "-Copt-level=2", "-Cpanic=abort", "-Clink-arg=-s",
            "-Clink-arg=-T/build/prog.ld", "--target", TARGET, &from, "-o", &to,
        ];
        let out = self.container("build", (&ws, "/build"), 120, &[], &command)?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Ok(Some(format!(
                "{source} does not build:\n{}",
                first_error(&err)
            )));
        }
        let small = fs::symlink_metadata(ws.join(name))
            .is_ok_and(|m| m.file_type().is_file() && m.len() <= SERVER_MAX);
        Ok((!small).then(|| format!("{source} makes a program over 4 MiB")))
    }

    /// Compile every program and run it on Linux. The compiled programs stay
    /// for [`Lab::boot`].
    pub fn linux(&self, cases: &[(u32, Vec<Case>)]) -> Result<Vec<Vec<Vec<Answer>>>, InfraError> {
        for (id, _, p) in programs(cases) {
            self.put(&format!("programs/{id}.rs"), p.source.as_bytes())?;
            if let Some(keys) = p.keys() {
                self.put(&format!("programs/{id}.keys"), keys.as_bytes())?;
            }
        }
        // What runs one after the other in one folder; `-`: no files.
        let mut groups = String::new();
        for (t, (ticket, cs)) in cases.iter().enumerate() {
            for (c, case) in cs.iter().enumerate() {
                let ids = programs(cases).filter(|p| p.1 == (t, c)).map(|p| p.0);
                if let Some(Server::Ours(held)) = &case.server {
                    let held = format!("const FIRST: &[(&str, usize, usize)] = &{held:?};");
                    let answer = ANSWERS[usize::from(*ticket < 18)];
                    let server = SERVER.replace(HOLDS_NOTHING, &held);
                    self.put(
                        &format!("programs/files.{ticket}-{c}.rs"),
                        server.replace(ANSWERS[0], answer).as_bytes(),
                    )?;
                }
                if case.disk.as_ref().is_some_and(|d| d.ours) {
                    let name = format!("programs/disk.{ticket}-{c}.rs");
                    self.put(&name, DRIVER.as_bytes())?;
                }
                if case.screen.as_ref().is_some_and(|s| s.ours) {
                    let name = format!("programs/screen.{ticket}-{c}.rs");
                    self.put(&name, SCREEN.as_bytes())?;
                }
                if case.server.is_none() && case.disk.is_none() && case.screen.is_none() {
                    ids.for_each(|id| groups.push_str(&format!("- {id}\n")));
                    continue;
                }
                let ids: Vec<String> = ids.collect();
                if case.disk.as_ref().is_some_and(|d| d.kept) {
                    // The folder of the boot before, and after its programs.
                    groups.truncate(groups.trim_end().len());
                    groups.push_str(&format!(" {}\n", ids.join(" ")));
                    continue;
                }
                let folder = format!("folders/{ticket}-{c}");
                let _ = fs::remove_dir_all(self.dir.join(&folder));
                fs::create_dir_all(self.dir.join(&folder))
                    .map_err(|e| fault("make a folder", e))?;
                if let Some(Server::Ours(held)) = &case.server {
                    for (name, size, base) in held {
                        let bytes = super::cases::filled(*size, *base);
                        self.put(&format!("{folder}/{name}"), &bytes)?;
                    }
                }
                if let Some(d) = case.disk.as_ref().filter(|d| d.compared) {
                    let bytes = super::cases::filled(d.sectors * 512, d.base);
                    self.put(&format!("{folder}/disk"), &bytes)?;
                }
                groups.push_str(&format!("{folder} {}\n", ids.join(" ")));
            }
        }
        self.put("groups", groups.as_bytes())?;
        let results = self.drive("linux", 600)?;
        let mut all: Vec<Vec<Vec<Answer>>> = cases
            .iter()
            .map(|(_, cs)| cs.iter().map(|_| Vec::new()).collect())
            .collect();
        for (id, (t, c), _) in programs(cases) {
            let how = find(&results, &id)?;
            let end = match how.strip_prefix("rc ").and_then(|n| n.parse::<i32>().ok()) {
                Some(n) if n >= 0 => format!("exit {n}"),
                Some(n) => format!("killed {}", -n),
                None => return Err(InfraError(format!("Linux could not answer: {id} {how}"))),
            };
            let output = fs::read(self.dir.join(format!("programs/{id}.out")))
                .map_err(|e| fault("read Linux's output", e))?;
            all[t][c].push(Answer { output, end });
        }
        Ok(all)
    }

    /// Boot the kernel once per case. `None`: not run, because another boot of the ticket
    /// hung, or because the model has no server for it (`served`); or it ran out of time beside
    /// others and got no run alone, because another one had hung there too (R166 F2).
    pub fn boot(
        &self,
        cases: &[(u32, Vec<Case>)],
        served: &dyn Fn(&Case) -> bool,
    ) -> Result<Vec<Vec<Option<Boot>>>, InfraError> {
        // Boots that follow each other on one disk are one line.
        let [mut rows, mut cuts, mut cores, mut keys] = [const { String::new() }; 4];
        for (t, (ticket, cs)) in cases.iter().enumerate() {
            for (c, case) in cs.iter().enumerate() {
                if !served(case) {
                    let _ = fs::remove_file(self.dir.join(format!("bundles/{ticket}-{c}")));
                    continue;
                }
                let kept = case.disk.as_ref().is_some_and(|d| d.kept);
                rows.push_str(if kept { " " } else { "\n" });
                rows.push_str(&format!("{ticket}-{c}"));
                if case.cores > 1 {
                    cores.push_str(&format!("{ticket}-{c} {}\n", case.cores));
                }
                for p in &case.programs {
                    if let Some(pressed) = p.keys() {
                        // Side by side one key waits until all others have ended.
                        let ends = match case.order {
                            super::cases::Order::Free => case.programs.len() - 1,
                            _ => 0,
                        };
                        keys.push_str(&format!("{ticket}-{c} {} {pressed} 3 {ends}\n", p.name));
                    }
                }
                if let Some(cut) = case.disk.as_ref().and_then(|d| d.cut.as_ref()) {
                    cuts.push_str(&format!(
                        "{ticket}-{c} {} {} {} {}{}{}\n",
                        u8::from(cut.early),
                        cut.after,
                        cut.place,
                        cut.eighths,
                        if case.counted.is_empty() { "" } else { "\t" },
                        case.counted
                    ));
                }
                if let Some(d) = case.disk.as_ref().filter(|d| !d.kept) {
                    let bytes = match d.base {
                        0 => vec![0; d.sectors as usize * 512],
                        base => super::cases::filled(d.sectors * 512, base),
                    };
                    self.put(&format!("disks/{ticket}-{c}"), &bytes)?;
                }
                let mut files = vec![("init".to_string(), case.init.clone().into_bytes())];
                files.extend(case.files.iter().cloned());
                let server = case.server.as_ref().map(|s| (*s != Server::Own, "files"));
                let driver = case.disk.as_ref().map(|d| (d.ours, "disk"));
                let screen = case.screen.as_ref().map(|s| (s.ours, "screen"));
                let swap = case.swap().then_some((false, "swap"));
                let all = driver.into_iter().chain(server).chain(screen).chain(swap);
                for (ours, name) in all {
                    let path = if ours {
                        format!("programs/{name}.{ticket}-{c}.elf")
                    } else {
                        format!("ws/{name}")
                    };
                    let elf = fs::read(self.dir.join(path))
                        .map_err(|e| fault("read a compiled server", e))?;
                    files.push((name.to_string(), elf));
                }
                for (id, at, p) in programs(cases) {
                    if at == (t, c) {
                        let elf = fs::read(self.dir.join(format!("programs/{id}.elf")))
                            .map_err(|e| fault("read a compiled program", e))?;
                        files.push((p.name.clone(), elf));
                    }
                }
                self.put(
                    &format!("bundles/{ticket}-{c}"),
                    &super::cases::bundle(&files),
                )?;
            }
        }
        self.put("rows", rows.trim_start().as_bytes())?;
        self.put("cuts", cuts.as_bytes())?;
        self.put("cores", cores.as_bytes())?;
        self.put("keys", keys.as_bytes())?;
        let limits: String = cases
            .iter()
            .map(|(t, _)| {
                let seconds = self.boot_seconds.unwrap_or(super::cases::seconds(*t));
                format!("{t} {seconds} {}\n", super::cases::second_run(*t))
            })
            .collect();
        self.put("limits", limits.as_bytes())?;
        let results = self.drive("boot", TRIES_SECS + LAST_TRY_SECS)?;
        let mut all = Vec::new();
        for (ticket, cs) in cases {
            let mut one = Vec::new();
            for (c, case) in cs.iter().enumerate() {
                let id = format!("{ticket}-{c}");
                if !served(case) {
                    one.push(None);
                    continue;
                }
                let ended = find(&results, &id)?;
                one.push(if ended == "skipped" || ended == "slow" {
                    None
                } else if ended == LATE {
                    Some(Boot {
                        serial: Vec::new(),
                        ended,
                        disk: None,
                        screen: None,
                    })
                } else {
                    Some(Boot {
                        serial: fs::read(self.dir.join(format!("bundles/{id}.out")))
                            .map_err(|e| fault("read the serial output", e))?,
                        ended,
                        disk: match &case.disk {
                            Some(d) if d.compared => self.compare(&id)?,
                            _ => None,
                        },
                        screen: self.pictures(&id, case)?,
                    })
                });
            }
            all.push(one);
        }
        Ok(all)
    }

    /// The first picture in which the machine's screen is not what the program made
    /// on Linux.
    fn pictures(&self, id: &str, case: &Case) -> Result<Option<(String, String)>, InfraError> {
        // The folder of the first boot on this disk.
        let folder = match case.disk.as_ref().is_some_and(|d| d.kept) {
            true => {
                let (ticket, n) = id.split_once('-').expect("<ticket>-<case>");
                let n: usize = n.parse().expect("a number");
                format!("{ticket}-{}", n - 1)
            }
            false => id.to_string(),
        };
        for p in &case.programs {
            for n in 0..p.keys().map_or(0, str::len) {
                let want = self
                    .dir
                    .join(format!("folders/{folder}/{}.{n}.ppm", p.name));
                let want = fs::read(want).map_err(|e| fault("read Linux's picture", e))?;
                let got = self.dir.join(format!("bundles/{id}.{}.{n}.ppm", p.name));
                let got = fs::read(got).unwrap_or_default();
                if let Some(why) = super::cases::seen(&want, &got) {
                    return Ok(Some((
                        p.name.clone(),
                        format!("frame {n} of {}: {why}", p.name),
                    )));
                }
            }
        }
        Ok(None)
    }

    /// The first sector in which the machine's disk is not Linux's file.
    fn compare(&self, id: &str) -> Result<Option<String>, InfraError> {
        let read = |path: String| {
            fs::read(self.dir.join(path)).map_err(|e| fault("read a disk after its boot", e))
        };
        let (want, got) = (
            read(format!("folders/{id}/disk"))?,
            read(format!("disks/{id}"))?,
        );
        let differ = |(a, b): (&[u8], &[u8])| a != b;
        let wrong: Vec<usize> = want
            .chunks(512)
            .zip(got.chunks(512))
            .enumerate()
            .filter(|(_, c)| differ(*c))
            .map(|c| c.0)
            .collect();
        let Some(&first) = wrong.first() else {
            return Ok((want.len() != got.len()).then(|| "the disk has another size now".into()));
        };
        let start = |all: &[u8]| -> String {
            let line = &all[first * 512..first * 512 + 512];
            let from = (0..512).find(|i| want[first * 512 + i] != got[first * 512 + i]);
            let from = from.unwrap_or(0).min(496);
            let hex: Vec<String> = line[from..from + 16]
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            format!("{} (from byte {from})", hex.join(" "))
        };
        Ok(Some(format!(
            "every line is right, but not the disk after the boot: {} sectors differ, the first is {first}\n  expected: {}\n  got:      {}",
            wrong.len(),
            start(&want),
            start(&got)
        )))
    }

    fn drive(&self, mode: &str, seconds: u32) -> Result<Vec<(String, String)>, InfraError> {
        open_up(&self.dir).map_err(|e| fault("open the lab", e))?;
        let _ = fs::remove_file(self.dir.join("results"));
        let out = self.container(
            mode,
            (&self.dir, "/lab"),
            seconds,
            &[
                ("SDB_OS_JOBS", &self.jobs.to_string()),
                ("SDB_OS_TRIES_SECONDS", &self.tries_seconds.to_string()),
            ],
            &["python3", "-I", "/lab/drive.py", mode],
        )?;
        let text = fs::read_to_string(self.dir.join("results")).unwrap_or_default();
        finished(&text).ok_or_else(|| {
            let err = String::from_utf8_lossy(&out.stderr);
            InfraError(format!(
                "the {mode} run did not finish ({}): {}",
                out.status,
                err.lines().last().unwrap_or("no message")
            ))
        })
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// The driver's results; `None` when it did not reach its last line.
pub fn finished(text: &str) -> Option<Vec<(String, String)>> {
    text.ends_with("DONE\n").then(|| {
        text.lines()
            .filter_map(|l| l.split_once(' '))
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    })
}

type Place = (usize, usize);

/// Every program with a name of its own: `<name>.<ticket>-<case>`.
fn programs(
    cases: &[(u32, Vec<Case>)],
) -> impl Iterator<Item = (String, Place, &super::programs::Program)> {
    cases.iter().enumerate().flat_map(|(t, (ticket, cs))| {
        cs.iter().enumerate().flat_map(move |(c, case)| {
            case.programs
                .iter()
                .map(move |p| (format!("{}.{ticket}-{c}", p.name), (t, c), p))
        })
    })
}

fn find(results: &[(String, String)], id: &str) -> Result<String, InfraError> {
    results
        .iter()
        .find(|r| r.0 == id)
        .map(|r| r.1.clone())
        .ok_or_else(|| InfraError(format!("no result for {id}")))
}

fn fault(what: &str, e: std::io::Error) -> InfraError {
    InfraError(format!("sdb-os could not {what}: {e}"))
}

/// The containers run as the image's own user, so the copies are open to all.
fn open_up(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    // A build leaves files of another user behind; the folder itself is ours.
    let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o777));
    for e in fs::read_dir(dir)?.flatten() {
        let kind = e.file_type()?;
        if kind.is_dir() && e.file_name() != "target" {
            open_up(&e.path())?;
        } else if kind.is_file() {
            let _ = fs::set_permissions(e.path(), fs::Permissions::from_mode(0o666));
        }
    }
    Ok(())
}

/// Copy `src/`: regular files only. Links, other manifests (a vendored
/// crate), C sources and built objects are refused by name.
pub(super) fn copy_sources(from: &Path, to: &Path, count: &mut usize) -> Result<(), String> {
    let Ok(entries) = fs::read_dir(from) else {
        return Err("no src/ folder at the workspace root".into());
    };
    fs::create_dir_all(to).map_err(|e| format!("copying src/: {e}"))?;
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let shown = e.path().display().to_string();
        let shown = shown.rsplit_once("/src/").map_or(shown.as_str(), |s| s.1);
        let kind = e.file_type().map_err(|e| e.to_string())?;
        if kind.is_symlink() {
            return Err(format!(
                "src/{shown} is a link; the build copies plain files"
            ));
        }
        if kind.is_dir() {
            copy_sources(&e.path(), &to.join(&name), count)?;
            continue;
        }
        *count += 1;
        if *count > FILES_MAX {
            return Err(format!("src/ has more than {FILES_MAX} files"));
        }
        let ending = name.rsplit_once('.').map_or("", |n| n.1);
        if name == "Cargo.toml" {
            return Err(format!(
                "src/{shown}: a second crate; the kernel is one crate without dependencies"
            ));
        }
        if matches!(
            ending,
            "a" | "o" | "so" | "rlib" | "elf" | "bin" | "c" | "h"
        ) {
            return Err(format!(
                "src/{shown}: only Rust and assembly sources are allowed"
            ));
        }
        let len = e.metadata().map_or(u64::MAX, |m| m.len());
        if !kind.is_file() || len > SOURCE_MAX {
            return Err(format!("src/{shown} is not a plain file under 4 MiB"));
        }
        fs::copy(e.path(), to.join(&name)).map_err(|e| format!("copying src/{shown}: {e}"))?;
    }
    Ok(())
}

/// The first error of a cargo log, at most 30 lines.
pub fn first_error(log: &str) -> String {
    let lines: Vec<&str> = log.lines().collect();
    let from = lines
        .iter()
        .position(|l| l.starts_with("error"))
        .unwrap_or(lines.len().saturating_sub(30));
    let part: Vec<&str> = lines[from..]
        .iter()
        .enumerate()
        .take_while(|(i, l)| *i == 0 || (*i < 30 && !l.starts_with("error")))
        .map(|(_, l)| *l)
        .collect();
    part.join("\n").trim_end().to_string()
}
