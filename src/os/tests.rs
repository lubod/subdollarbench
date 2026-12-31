use super::*;
use crate::campaign::rules_version_of;
use crate::config::TaskType;

/// R142 C2: a run carries its own campaign's rules version.
#[test]
fn r142_c2_each_campaign_has_its_own_rules_version() {
    assert_eq!(rules_version_of("os"), RULES_VERSION);
    assert_eq!(rules_version_of("sql"), crate::report::rules::RULES_VERSION);
    // A retired task keeps the old answer.
    assert_eq!(
        rules_version_of("redis"),
        crate::report::rules::RULES_VERSION
    );
    for (task, version) in [
        (TaskType::Os, RULES_VERSION),
        (TaskType::Sql, crate::report::rules::RULES_VERSION),
    ] {
        let stamp = crate::report::rules::fingerprint_for(task);
        assert!(stamp.starts_with(&format!("{version}+")), "{task}: {stamp}");
        assert_eq!(TaskType::from_name(&task.to_string()), Some(task));
    }
}

/// R142 C4: tickets 0-20 of an sdb-os ladder load; ticket 21 does not.
#[test]
fn r142_c4_an_os_campaign_loads() {
    let root = std::env::temp_dir().join(format!("r142-c4-load-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("sdb-os");
    std::fs::create_dir_all(dir.join("stages")).unwrap();
    std::fs::write(dir.join("stages/0.md"), "# Ticket 0\n").unwrap();
    let write = |accept: u32| {
        let spec = serde_json::json!({
            "name": "sdb-os", "version": 1, "task": "os", "title": "t",
            "description": "d", "ladder": "continue",
            "stages": [{"id": 0, "type": "genesis", "title": "Boot", "prompt": "stages/0.md",
                "acceptance": {"os_stages": [accept]}, "budget_usd": 0.2, "max_turns": 200}],
        });
        std::fs::write(dir.join("campaign.json"), spec.to_string()).unwrap();
        crate::campaign::load_campaign_from(&root, "sdb-os")
    };
    assert_eq!(write(0).unwrap().spec.task, "os");
    let tickets = cases::TITLES.len() as u32;
    write(tickets - 1).unwrap();
    assert!(write(tickets).is_err(), "ticket {tickets} was accepted");
    let _ = std::fs::remove_dir_all(&root);
}

use super::cases::{bundle, cases, checksum, judge, Answer, Case, Order, READY};
use std::fs;
use std::path::PathBuf;

/// R161 E1: a career may go on under newer rules because tickets 0-20 are the
/// same. What a model reads and what it is graded on, as it was on `os.2`.
#[test]
fn r161_e1_the_old_tickets_did_not_change() {
    let root = crate::config::get_repo_root().join("campaigns/sdb-os");
    let spec: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join("campaign.json")).unwrap()).unwrap();
    let mut shared = [PROMPT_TEXTS, &given::FILES.map(|f| f.1)]
        .concat()
        .join("\n");
    shared.push_str(programs::LAB);
    shared.push_str(programs::TALK);
    let mut sums = vec![checksum(shared.as_bytes())];
    for ticket in 0..=20u32 {
        let stage = &spec["stages"][ticket as usize];
        let prompt = root.join(stage["prompt"].as_str().unwrap());
        let mut text = format!("{stage}{}", fs::read_to_string(prompt).unwrap());
        text.push_str(&format!(
            "{} {}",
            cases::boots(ticket),
            cases::seconds(ticket)
        ));
        for seed in ["r161-a", "r161-b"] {
            for c in cases(ticket, seed) {
                // Not `{c:?}`: a field that a newer ticket adds changes nothing here.
                text.push_str(&format!(
                    "{}{:?}{:?}{:?}{:?}{:?}{}{:?}",
                    c.init, c.programs, c.files, c.order, c.server, c.disk, c.cores, c.screen
                ));
            }
        }
        sums.push(checksum(text.as_bytes()));
    }
    assert_eq!(
        sums, OS2_TICKETS,
        "a ticket of 0-20, or a text that all share, has changed"
    );
}
const PROMPT_TEXTS: &[&str] = &[
    EFFECTIVE_PROMPT,
    AGENTS_MD,
    TEST_COMMAND,
    CUTOFF_NUDGE,
    GUIDANCE,
];
/// The shared texts, then tickets 0-20.
const OS2_TICKETS: [u64; 22] = [
    5995384185028915966,
    9853786268950362325,
    10668581051264857104,
    6077344328906205862,
    14335867010168162488,
    12260626047275869161,
    16762319754030474141,
    10478711216801283145,
    520334878225261567,
    14193544599954886333,
    793464112241493912,
    1747537681946915951,
    3889602079942015338,
    12308116841127027079,
    8884731363158425546,
    12178412701147700831,
    17738446676621253951,
    6438833989900113772,
    17444546919342456434,
    17878396748038436878,
    302665406212060620,
    10407462239152272214,
];

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sdb-os-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// R143 O2: the same seed gives the same programs; another seed, boot or
/// ticket gives other ones; and nothing in a program says which it is.
#[test]
fn r143_o2_programs_come_from_the_seed() {
    let sources = |seed: &str| -> Vec<String> {
        (0..cases::TITLES.len() as u32)
            .flat_map(|t| cases(t, seed))
            .flat_map(|c| c.programs)
            // SQLite is one program; its script is another each time.
            .map(|p| p.source.clone() + sql::script_of(&p))
            .collect()
    };
    let (a, again, b) = (sources("one"), sources("one"), sources("two"));
    assert_eq!(a, again);
    assert!(a.len() > 100, "{}", a.len());
    let all: std::collections::HashSet<&String> = a.iter().chain(&b).collect();
    assert_eq!(all.len(), a.len() + b.len(), "two programs are the same");
    for s in &a {
        for mark in ["ticket", "sdb", "SDB", "seed"] {
            assert!(!s.contains(mark), "a program says {mark}");
        }
    }
    // Files and init lines come from the seed too.
    let zero = |s| cases(0, s).remove(0).files;
    assert_eq!(zero("one"), zero("one"));
    assert_ne!(zero("one"), zero("two"));
}

/// R143 O3: `bundle.py`, which the model gets, and the grader write the same
/// bytes; the README values of the checksum hold.
#[test]
fn r143_o3_the_given_bundle_tool_agrees() {
    let dir = temp("bundle");
    fs::write(dir.join("bundle.py"), given::FILES[3].1).unwrap();
    let files: Vec<(String, Vec<u8>)> = vec![
        ("init".into(), b"list\n".to_vec()),
        ("empty".into(), Vec::new()),
        ("page".into(), vec![7; 4096]),
        ("more".into(), vec![9; 4097]),
    ];
    for (n, d) in &files {
        fs::write(dir.join(n), d).unwrap();
    }
    let ok = std::process::Command::new("python3")
        .current_dir(&dir)
        .args(["-I", "bundle.py", "out", "init", "empty", "page", "more"])
        .status()
        .unwrap();
    assert!(ok.success());
    assert!(fs::read(dir.join("out")).unwrap() == bundle(&files));
    assert_eq!(checksum(b""), 0xcbf29ce484222325);
    assert_eq!(checksum(b"a"), 0xaf63dc4c8601ec8c);
    let _ = fs::remove_dir_all(&dir);
}

/// A case with made-up answers, and the perfect serial output for it.
fn played(ticket: u32) -> (Case, Vec<Answer>, String) {
    let case = cases(ticket, "judge").remove(3);
    let answers: Vec<Answer> = case
        .programs
        .iter()
        .enumerate()
        .map(|(i, p)| Answer {
            output: format!("{0}: one\n{0}: two\n{0}: three\n", p.name).into_bytes(),
            end: if i == 0 { "killed 11" } else { "exit 7" }.to_string(),
        })
        .collect();
    let mut out = format!("OpenSBI v1.3\r\n{READY}\r\n");
    if case.order != Order::Turn {
        for word in ["one", "two", "three"] {
            for p in &case.programs {
                out.push_str(&format!("{}: {word}\r\n", p.name));
            }
        }
        for (p, a) in case.programs.iter().zip(&answers) {
            out.push_str(&format!("[{}] {}\r\n", p.name, a.end));
        }
    } else {
        for (p, a) in case.programs.iter().zip(&answers) {
            out.push_str(&String::from_utf8_lossy(&a.output).replace('\n', "\r\n"));
            out.push_str(&format!("[{}] {}\r\n", p.name, a.end));
        }
    }
    (case, answers, out)
}

/// R143 O3: the comparison accepts the right output and nothing else, and its
/// message names the line and what the program did.
#[test]
fn r143_o3_the_judge_accepts_only_the_right_output() {
    for ticket in [1, 4] {
        let (case, answers, good) = played(ticket);
        let check = |out: &str, end: &str| judge(&case, &answers, out.as_bytes(), end);
        check(&good, "rc 0").unwrap();
        let (name, last) = (&case.programs[0].name, case.programs.last().unwrap());
        let wrong = [
            ("another word", good.replacen("two", "twa", 1)),
            (
                "a missing line",
                good.replacen(&format!("{name}: two\r\n"), "", 1),
            ),
            (
                "a line twice",
                good.replacen("two\r\n", &format!("two\r\n{name}: two\r\n"), 1),
            ),
            ("another signal", good.replacen("killed 11", "killed 4", 1)),
            (
                "no end line",
                good.replacen(&format!("[{}] exit 7\r\n", last.name), "", 1),
            ),
            ("a kernel's own message", format!("{good}debug\r\n")),
            ("never ready", good.replace(READY, "ready")),
        ];
        for (what, out) in wrong {
            let e = check(&out, "rc 0").expect_err(what);
            assert!(!e.is_empty());
        }
        for end in ["hang", "flood", "rc 1"] {
            assert!(check(&good, end).is_err(), "{end}");
        }
        let e = check(&good.replacen("two", "twa", 1), "rc 0").unwrap_err();
        for part in ["expected: ", "two", "twa", &case.programs[0].story()] {
            assert!(e.contains(part), "no {part:?} in: {e}");
        }
    }
    // One after the other is right for ticket 1 and wrong for ticket 4.
    let (case, answers, _) = played(4);
    let mut out = format!("{READY}\n");
    for (p, a) in case.programs.iter().zip(&answers) {
        out.push_str(&String::from_utf8_lossy(&a.output));
        out.push_str(&format!("[{}] {}\n", p.name, a.end));
    }
    let e = judge(&case, &answers, out.as_bytes(), "rc 0").unwrap_err();
    assert!(e.contains("did not share the processor"), "{e}");
}

/// Run the container's driver on this host, with stand-ins for QEMU.
fn drive(name: &str, qemu: Option<&str>) -> (String, f64) {
    let (text, seconds, _) = drive_with(name, qemu, &[]);
    (text, seconds)
}

/// The same with other settings. Also the names of the boots, one for each run, if the
/// stand-in writes them to `$SDB_OS_LAB/ran`.
fn drive_with(name: &str, qemu: Option<&str>, env: &[(&str, &str)]) -> (String, f64, String) {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp(name);
    for sub in ["bundles", "bin"] {
        fs::create_dir_all(dir.join(sub)).unwrap();
    }
    for id in ["1-0", "1-1", "1-2", "1-3", "2-0"] {
        fs::write(dir.join("bundles").join(id), b"x").unwrap();
    }
    fs::write(dir.join("rows"), "1-0\n1-1\n1-2\n1-3\n2-0\n").unwrap();
    // Ticket 1 has the time of SDB_OS_BOOT_SECONDS, unless a test says it here.
    let limits = env
        .iter()
        .find(|e| e.0 == "limits")
        .map_or("2 5 2\n", |e| e.1);
    fs::write(dir.join("limits"), limits).unwrap();
    if let Some(script) = qemu {
        let path = dir.join("bin/qemu-system-riscv64");
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let python = std::process::Command::new("sh")
        .args(["-c", "command -v python3"])
        .output()
        .unwrap();
    let started = Instant::now();
    let _ = std::process::Command::new(String::from_utf8_lossy(&python.stdout).trim())
        .args(["-I", "-c", include_str!("lab/drive.py"), "boot"])
        .env("SDB_OS_LAB", &dir)
        .env("SDB_OS_JOBS", "1")
        .env("SDB_OS_BOOT_SECONDS", "0.3")
        .env("PATH", dir.join("bin"))
        .envs(env.iter().copied())
        .output()
        .unwrap();
    let text = fs::read_to_string(dir.join("results")).unwrap_or_default();
    let ran = fs::read_to_string(dir.join("ran")).unwrap_or_default();
    let _ = fs::remove_dir_all(&dir);
    (text, started.elapsed().as_secs_f64(), ran)
}

/// R166 F1, F2: each boot that ran out of time gets a second run with twice the time, until
/// one hangs there too; the slow ones that then got none are no failures. When the check has
/// taken too long, there are no second runs.
#[test]
fn r166_f1_every_slow_boot_gets_a_second_run() {
    // A boot may take 0.8 s, 1.6 s alone. All of ticket 1 take 1.1 s, one of them for ever.
    let qemu = |hangs: &str| {
        format!("#!/bin/sh\nb=\"${{*##*bundles/}}\"; b=\"${{b%%,*}}\"; echo $b >> $SDB_OS_LAB/ran\ncase $b in {hangs}) exec /bin/sleep 9;; 1-*) exec /bin/sleep 1.1;; esac\necho up\n")
    };
    let run = |name: &str, hangs: &str, tries: &str| {
        let env = [
            ("SDB_OS_JOBS", "4"),
            ("SDB_OS_BOOT_SECONDS", "0.8"),
            ("SDB_OS_TRIES_SECONDS", tries),
        ];
        let (text, _, ran) = drive_with(name, Some(&qemu(hangs)), &env);
        let got = super::lab::finished(&text).expect(&text);
        let all: Vec<String> = got.into_iter().map(|r| r.1).collect();
        (all.join(","), ran.lines().count())
    };
    let slow = run("slow", "none", "60");
    assert_eq!(slow, ("rc 0,rc 0,rc 0,rc 0,rc 0".into(), 9));
    let first = run("first-hangs", "1-0", "60");
    assert_eq!(first, ("hang,slow,slow,slow,rc 0".into(), 6));
    let third = run("third-hangs", "1-2", "60");
    assert_eq!(third, ("rc 0,rc 0,hang,slow,rc 0".into(), 8));
    // Ticket 19: its second run gets the same time once more.
    let env = [("SDB_OS_JOBS", "4"), ("limits", "1 0.8 1\n2 5 2\n")];
    let (text, _, _) = drive_with("same-time", Some(&qemu("none")), &env);
    assert!(text.starts_with("1-0 hang\n1-1 slow\n"), "{text}");
    let late = run("late", "none", "0");
    assert_eq!(late, ("late,late,late,late,rc 0".into(), 5));
}

/// R159 L4: tickets 17, 18, 24 and 26 have 30 seconds for a boot and say so, the others
/// 10, and a ticket's limit is its own.
#[test]
fn r159_l4_some_tickets_have_more_time() {
    let more: Vec<u32> = (0..super::cases::TITLES.len() as u32)
        .filter(|t| super::cases::seconds(*t) != 10)
        .collect();
    assert_eq!(more, [17, 18, 24, 26]);
    let same: Vec<u32> = (0..super::cases::TITLES.len() as u32)
        .filter(|t| super::cases::second_run(*t) != 2)
        .collect();
    assert_eq!(same, [19], "R166 F1: whose second run gets no more time");
    let stages = crate::config::get_repo_root().join("campaigns/sdb-os/stages");
    for (stage, seconds) in [
        ("0_boot", 10),
        ("17_again", 30),
        ("18_hostile", 30),
        ("24_paging", 30),
        ("26_whole", 30),
    ] {
        let prompt = fs::read_to_string(stages.join(stage).join("prompt.md")).unwrap();
        assert!(prompt.contains(&format!("{seconds} seconds")), "{stage}");
        let ticket = stage.split('_').next().unwrap().parse().unwrap();
        assert_eq!(super::cases::seconds(ticket), seconds, "{stage}");
    }
    // Both boots take 0.9 s; ticket 1 has 0.3 s and one more try of 0.6, ticket 2 has 5.
    let slow = "#!/bin/sh\ncase \"$*\" in *bundles/1-0,*|*bundles/2-0,*) exec /bin/sleep 0.9;; esac\necho up\n";
    let (text, _) = drive("limits", Some(slow));
    let got = super::lab::finished(&text).expect(&text);
    let of = |id: &str| got.iter().find(|r| r.0 == id).unwrap().1.as_str();
    assert_eq!([of("1-0"), of("2-0")], ["hang", "rc 0"], "{text}");
}

/// R143 O3: without QEMU the run has no last line, which is a fault of the
/// harness; a kernel that hangs costs its ticket two short waits, not one per
/// boot, and leaves the other tickets alone.
#[test]
fn r143_o3_a_missing_qemu_is_a_fault_and_a_hang_is_short() {
    let (none, _) = drive("noqemu", None);
    assert!(super::lab::finished(&none).is_none(), "{none}");

    let hang = "#!/bin/sh\ncase \"$*\" in *bundles/1-1*) exec /bin/sleep 9;; esac\necho up\n";
    let (text, seconds) = drive("hang", Some(hang));
    let got = super::lab::finished(&text).expect(&text);
    let of = |id: &str| got.iter().find(|r| r.0 == id).unwrap().1.clone();
    assert_eq!(
        [of("1-0"), of("1-1"), of("1-2"), of("1-3"), of("2-0")],
        ["rc 0", "hang", "skipped", "skipped", "rc 0"]
    );
    assert!(seconds < 5.0, "{seconds} s");

    let flood =
        "#!/bin/sh\nwhile :; do echo aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa; done\n";
    let (text, _) = drive("flood", Some(&flood.replace("aaaa", &"a".repeat(4000))));
    let got = super::lab::finished(&text).expect(&text);
    assert!(
        got.iter()
            .all(|r| r.1 == "flood" || r.1 == "hang" || r.1 == "skipped"),
        "{text}"
    );
    assert_eq!(got[0].1, "flood", "{text}");
}

/// R143 O5: crates, patches, build scripts, a second crate, C and links are
/// refused; the reference and a kernel in several files are not.
#[test]
fn r143_o5_no_crates_and_no_vendored_kernel() {
    let reference = crate::config::get_repo_root().join("campaigns/sdb-os/reference");
    let manifest = fs::read_to_string(reference.join("Cargo.toml")).unwrap();
    let verdict = |setup: &dyn Fn(&Path)| -> Option<String> {
        let dir = temp("rules");
        fs::create_dir_all(dir.join("src/mm")).unwrap();
        fs::write(dir.join("Cargo.toml"), &manifest).unwrap();
        fs::write(dir.join("src/main.rs"), "mod mm;\n// like xv6\n").unwrap();
        fs::write(dir.join("src/mm/mod.rs"), "pub fn build() {}\n").unwrap();
        fs::write(dir.join("src/trap.S"), "nop\n").unwrap();
        setup(&dir);
        let mut n = 0;
        let out = rules_violation(&dir).or_else(|| {
            super::lab::copy_sources(&dir.join("src"), &dir.join("copy"), &mut n).err()
        });
        let _ = fs::remove_dir_all(&dir);
        out
    };
    assert_eq!(rules_violation(&reference), None);
    assert_eq!(verdict(&|_| ()), None);
    let add = |text: &'static str| {
        let manifest = manifest.clone();
        move |d: &Path| fs::write(d.join("Cargo.toml"), format!("{manifest}\n{text}\n")).unwrap()
    };
    let write = |rel: &'static str| move |d: &Path| fs::write(d.join(rel), "x").unwrap();
    type Setup = Box<dyn Fn(&Path)>;
    let refused: Vec<(&str, Setup)> = vec![
        ("a crate", Box::new(add("[dependencies]\nriscv = \"0.11\""))),
        (
            "a patch",
            Box::new(add("[patch.crates-io]\na = { path = \"x\" }")),
        ),
        ("a build script", Box::new(write("build.rs"))),
        (
            "a named build script",
            Box::new({
                let m =
                    manifest.replace("edition = \"2021\"", "edition = \"2021\"\nbuild = \"x.rs\"");
                move |d: &Path| fs::write(d.join("Cargo.toml"), &m).unwrap()
            }),
        ),
        ("a second crate", Box::new(write("src/mm/Cargo.toml"))),
        ("C", Box::new(write("src/mm/vm.c"))),
        ("an object", Box::new(write("src/kernel.o"))),
        (
            "a link",
            Box::new(|d: &Path| std::os::unix::fs::symlink("/etc", d.join("src/etc")).unwrap()),
        ),
    ];
    for (what, setup) in &refused {
        assert!(verdict(setup.as_ref()).is_some(), "{what} was accepted");
    }
}

/// R143 O3: a fair kernel can't fail ticket 4: each program's first line needs
/// almost no work, and its rest far more than one slice of 10 ms.
#[test]
fn r143_o3_ticket_4_is_fair_to_a_fair_kernel() {
    use super::programs::Step;
    for seed in ["a", "b", "c", "d"] {
        for p in cases(4, seed).into_iter().flat_map(|c| c.programs) {
            assert!(matches!(p.steps[0], Step::Say(_)), "{}", p.story());
            let rounds: u64 = p
                .steps
                .iter()
                .map(|s| match s {
                    Step::Mix { rounds, .. } => *rounds,
                    _ => 0,
                })
                .sum();
            // Twelve operations a round, one instruction each at the least.
            assert!(rounds * 12 > 2 * 10_000_000, "{}", p.story());
        }
    }
}

/// R143 O1: the campaign loads, and its phase stays under the $0.99 cap.
#[test]
fn r143_o1_the_campaign_loads() {
    let lc = crate::campaign::load_campaign("sdb-os").unwrap();
    assert_eq!(lc.spec.stages.len(), cases::TITLES.len());
    let mut total = [0.0; 5];
    for (s, title) in lc.spec.stages.iter().zip(cases::TITLES) {
        assert_eq!(s.title, title);
        let phase = lc.spec.phases.iter().position(|p| p.stages.contains(&s.id));
        total[phase.unwrap()] += s.budget_usd;
        let prompt = fs::read_to_string(lc.root.join(&s.prompt)).unwrap();
        assert!(prompt.contains("/workspace/READY"), "{}", s.prompt);
    }
    // Whole cents: a sum of floating-point numbers can be a hair above 0.99.
    let cents = total.map(|t: f64| (t * 100.0).round());
    assert!(cents.iter().all(|c| *c <= 99.0), "{total:?}");
}

// ---- Proofs that need the sdb-os image: `scripts/os-proofs.sh`, never
// beside a cell. They are `#[ignore]`d, so no gate and no CI run starts them.

fn reference() -> PathBuf {
    crate::config::get_repo_root().join("campaigns/sdb-os/reference")
}

fn graded(exam: &mut Exam, workdir: &Path) -> Vec<StageResult> {
    exam.grade(workdir, true, &|_| ())
        .expect("no harness fault")
}

/// R143 O4: the reference passes every ticket, 24 boots each.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r143_o4_proof_the_reference_passes() {
    passes(&[0, 1, 2, 3, 4]);
}

/// A script in the model's image, on this workspace; what it printed.
fn in_the_image(dir: &Path, script: &str) -> String {
    let out = std::process::Command::new("docker")
        .args(["run", "--rm", "--pull=never", "--network", "none"])
        .args(["--cpus=2.0", "--memory=2g", "--name"])
        .arg(format!("sdb-os-boot-proof-tools-{}", std::process::id()))
        .arg("-v")
        .arg(format!("{}:/workspace", dir.display()))
        .args(["-w", "/workspace", IMAGE, "bash", "-c", script])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert!(
        out.status.success(),
        "{script}: {text}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    text
}

/// R143 O1: the tools a model gets work as the prompts say, in its own image
/// and without a network: a kernel made of `boot.rs` boots with `run.sh`, and
/// the example program does the same on Linux and on the reference.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r143_o4_proof_the_given_tools_work() {
    use std::os::unix::fs::PermissionsExt;
    let run = in_the_image;
    let dir = temp("tools");
    fs::create_dir_all(dir.join("src")).unwrap();
    for d in [dir.clone(), dir.join("src")] {
        fs::set_permissions(d, fs::Permissions::from_mode(0o777)).unwrap();
    }
    for f in ["Cargo.toml", "Cargo.lock"] {
        fs::copy(reference().join(f), dir.join(f)).unwrap();
    }
    give_files(&dir).unwrap();

    // A first kernel, as ticket 0 suggests: boot.rs and a few lines.
    let first = "#![no_std]\n#![no_main]\nmod boot;\n#[no_mangle]\nextern \"C\" fn kmain() -> ! {\n    for b in b\"sdb-os: ready\\n\" { boot::putchar(*b) }\n    boot::power_off()\n}\n#[panic_handler]\nfn panic(_: &core::panic::PanicInfo) -> ! { loop {} }\n";
    fs::write(dir.join("src/main.rs"), first).unwrap();
    fs::copy(dir.join("boot.rs"), dir.join("src/boot.rs")).unwrap();
    let out = run(
        &dir,
        "printf 'list\\n' > /tmp/list && ./run.sh /tmp/list link.ld run.sh",
    );
    assert!(out.ends_with("sdb-os: ready\n"), "{out}");

    // Ticket 1's self-test, on the reference.
    fs::remove_file(dir.join("src/boot.rs")).unwrap();
    fs::copy(reference().join("src/main.rs"), dir.join("src/main.rs")).unwrap();
    let linux = run(
        &dir,
        "rustc --edition 2021 -Copt-level=2 -Cpanic=abort -Clink-arg=-Tprog.ld --target riscv64gc-unknown-none-elf hello.rs -o /tmp/hello && { qemu-riscv64 -0 hello /tmp/hello; echo \"[hello] exit $?\"; }",
    );
    assert_eq!(linux, "hello: hello\n[hello] exit 7\n");
    let kernel = run(
        &dir,
        "touch src/main.rs; printf 'run hello\\n' > /tmp/run && ./run.sh /tmp/run hello.rs",
    );
    assert!(
        kernel.ends_with(&format!("sdb-os: ready\n{linux}")),
        "{kernel}"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// Bugs a kernel can have: what to change in the reference, and the ticket
/// that must notice.
type Bug = (&'static str, &'static str, &'static str, u32);
/// Between the places of a bug that needs several, and between what comes there.
const AND: &str = "\n&&\n";
const BUGS: [Bug; 14] = [
    ("list skips the last file", "(0..r32(BUNDLE + 8))", "(0..r32(BUNDLE + 8).saturating_sub(1))", 0),
    ("one register is lost in a trap", "\"ld s11, 216(a0)\"", "\"ld s11, 208(a0)\"", 1),
    ("the exit code keeps 7 bits", "stop(\"exit\", a0 & 255)", "stop(\"exit\", a0 & 127)", 1),
    ("fresh memory is dirty", "core::ptr::write_bytes(p as *mut u8, 0, 4096);", "", 1),
    ("argv[0] is empty", "[1, sp + 256, 0, 0,", "[1, sp + 200, 0, 0,", 1),
    ("the clock stands still", "asm!(\"rdtime {}\", out(reg) t) } if a0 > 1", "t = 5 } if a0 > 1", 1),
    ("code is writable", "if fl & 1 != 0 { X } else { 0 }", "if fl & 1 != 0 { X | W } else { 0 }", 2),
    ("data is executable", "if fl & 2 != 0 { W | R }", "if fl & 2 != 0 { W | R | X }", 2),
    ("kernel memory is open", "| V | R | W | X | AD; *(root", "| V | R | W | X | AD | U; *(root", 2),
    (
        "kernel memory is open at a second address",
        "add(3) = V | R | W | AD } Some(root)",
        "add(3) = V | R | W | AD; *(root as *mut usize).add(1) = 0x8000_0000usize >> 12 << 10 | V | R | W | U | AD } Some(root)",
        2,
    ),
    (
        "a buffer is checked on its first page only",
        "while done < len { if user(root, ptr.wrapping_add(done), R).is_none()",
        "if len > 0 { if user(root, ptr.wrapping_add(done), R).is_none()",
        3,
    ),
    ("an unknown call gives -1", "_ => -38 }", "_ => -1 }", 3),
    ("no time slices", "=> { tick(); again = false }", "=> { tick(); again = true }", 4),
    ("the machine stays on", "if !step() { off(false) }", "if !step() { loop {} }", 0),
];

/// R143 O4: every planted bug is caught by the ticket meant for it.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r143_o4_proof_planted_bugs_are_caught() {
    let missed: Vec<&str> = (0..5).flat_map(|t| missed(t, &BUGS, 1)).collect();
    assert!(missed.is_empty(), "missed: {missed:?}");
}

const SOURCES: [&str; 5] = [
    "src/main.rs",
    "servers/files.rs",
    "servers/disk.rs",
    "servers/screen.rs",
    "servers/swap.rs",
];

/// The bugs of one ticket that its grader does not notice. A bug is planted in
/// the source that has its text: the kernel or the file server.
/// The reference with one place changed, in a folder of its own.
fn changed(from: &str, to: &str) -> PathBuf {
    let dir = temp("bug");
    fs::create_dir_all(dir.join("src")).unwrap();
    for f in ["Cargo.toml", "Cargo.lock"] {
        fs::copy(reference().join(f), dir.join(f)).unwrap();
    }
    fs::create_dir_all(dir.join("servers")).unwrap();
    let mut places = 0;
    for f in SOURCES {
        let mut source = fs::read_to_string(reference().join(f)).unwrap();
        for (from, to) in from.split(AND).zip(to.split(AND)) {
            places += source.matches(from).count();
            source = source.replacen(from, to, 1);
        }
        fs::write(dir.join(f), source).unwrap();
    }
    assert_eq!(places, from.split(AND).count(), "to change: {from}");
    dir
}

/// The boots that planted bugs get: one seed (`SDB_OS_BUG_SEED`: another one), and less time,
/// because many of them hang.
fn exam_of_bugs(ticket: u32, check: usize) -> Exam {
    let id = format!("proof-bug{ticket}-{check}-{}", std::process::id());
    let mut seed = std::env::var("SDB_OS_BUG_SEED").unwrap_or("bugs".into());
    if check > 1 {
        seed += &check.to_string();
    }
    let mut exam = Exam::new(&id, &seed, &[ticket]).unwrap();
    exam.lab.boot_seconds = Some(match ticket {
        24 | 26 => 15,
        17.. => 6,
        _ => 3,
    });
    exam
}

/// R164 Q3: a kernel without a bug passes the same boots in the same time. Else a planted bug
/// would look caught when only the time was too short.
fn unchanged_passes(tickets: impl Iterator<Item = u32>) {
    for ticket in tickets {
        let started = std::time::Instant::now();
        let r = graded(&mut exam_of_bugs(ticket, 1), &reference()).remove(0);
        println!("ticket {ticket}: {:.0} s", started.elapsed().as_secs_f64());
        assert!(r.passed, "ticket {ticket}: {}", r.error.unwrap());
    }
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r164_q3_proof_no_bug_is_no_failure_to_13() {
    unchanged_passes(0..14);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r164_q3_proof_no_bug_is_no_failure_to_20() {
    unchanged_passes(14..21);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r164_q3_proof_no_bug_is_no_failure_to_26() {
    unchanged_passes(21..cases::TITLES.len() as u32);
}
fn missed(ticket: u32, bugs: &[Bug], check: usize) -> Vec<&'static str> {
    let mut missed = Vec::new();
    {
        let mut exam = exam_of_bugs(ticket, check);
        for (bug, good, bad, _) in bugs.iter().filter(|b| b.3 == ticket) {
            let dir = changed(good, bad);
            let r = graded(&mut exam, &dir).remove(0);
            keep(&exam);
            // With what it printed: nothing at all can also mean too little time.
            let first = r.error.as_deref().map(|e| {
                let lines: Vec<&str> = e.lines().take(3).map(str::trim).collect();
                lines.join(" | ").chars().take(300).collect::<String>()
            });
            println!(
                "ticket {ticket}, {bug}: {}",
                first.as_deref().unwrap_or("MISSED")
            );
            if std::env::var("SDB_OS_SHOW").is_ok_and(|b| b == *bug) {
                println!("{}", r.error.as_deref().unwrap_or(""));
            }
            if r.passed || r.error.is_some_and(|e| e.contains("[BUILD]")) {
                missed.push(*bug);
            }
            let _ = fs::remove_dir_all(&dir);
        }
    }
    missed
}

/// The planted bugs still apply to the reference (no container needed).
#[test]
fn r143_o4_the_planted_bugs_apply() {
    planted(&slow());
    let source = SOURCES
        .map(|f| fs::read_to_string(reference().join(f)).unwrap())
        .concat();
    let mut wrong = Vec::new();
    for (bug, good, bad, _) in BUGS
        .iter()
        .chain(&LATER)
        .chain(&TALKING)
        .chain(&CONSOLE)
        .chain(&FILES)
        .chain(&PIPING)
        .chain(&DRIVING)
        .chain(&KEEPING)
        .chain(&POWER)
        .chain(&BACK)
        .chain(&HOSTILE)
        .chain(&CORES)
        .chain(&PLAYING)
        .chain(&THREADS)
        .chain(&COPIES)
        .chain(&SIGNALS)
        .chain(&PAGING)
        .chain(&SQLITE)
        .chain(&WHOLE)
    {
        assert_eq!(good.split(AND).count(), bad.split(AND).count(), "{bug}");
        for (good, bad) in good.split(AND).zip(bad.split(AND)) {
            let places = source.matches(good).count();
            if places != 1 {
                wrong.push(format!("{bug}: {places} times {good}"));
                continue;
            }
            assert_ne!(
                source.replacen(good, bad, 1),
                source,
                "{bug} changes nothing"
            );
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// R144 P8: the same for tickets 5-7.
const LATER: [Bug; 21] = [
    ("sleeping does nothing", "p.state = State::Sleep(time()", "p.state = State::Sleep(0 & time()", 5),
    ("a sleeper keeps the processor", "p.state = State::Sleep(time().saturating_add(s.saturating_mul(10_000_000)).saturating_add(n.div_ceil(100) + 1)); return true }", "let t = time() + n.div_ceil(100) + 1; while time() < t {} 0 }", 5),
    ("the machine stops when all sleep", "    if alive { if COUNT > 1", "    if alive && first == usize::MAX { if COUNT > 1", 5),
    ("a sleeper waits for a quiet moment", "State::Sleep(t) if now < t =>", "State::Sleep(t) if now < t || PROCS.iter().any(|p| p.state == State::Ready) =>", 5),
    ("a bad time is taken", "(s as isize) < 0 || n >= 1_000_000_000", "false", 5),
    ("a sleeper wakes a little early", "n.div_ceil(100) + 1)); return true", "n / 101)); return true", 5),
    ("the child works in the parent's memory", "else { core::ptr::copy_nonoverlapping((e >> 10 << 12) as *const u8, p as *mut u8, 4096) }", "else { free(p); *new = e }", 6),
    ("the child gets the program as it was loaded", "let Some(p) = page() else { return false };", "let Some(p) = page() else { return false }; if level == 0 && e & W != 0 { *new = p >> 12 << 10 | e & 0x3ff; continue }", 6),
    ("wait takes any child", "|| pid != -1 && pid != p.pid as isize", "", 6),
    ("a killed child looks like one that ended", "let status = if why == \"exit\" { n << 8 } else { n };", "let status = n << 8;", 6),
    ("a child's memory is never given back", "drop_space(me.root, 2);\n    for e", "if me.parent == INIT { drop_space(me.root, 2) }\n    for e", 6),
    ("asking without waiting waits", "None if a2 & 1 != 0 => 0,", "", 6),
    ("a program without children waits for ever", "if any { None } else { Some(-10) }", "None", 6),
    ("munmap only says so", "if *s & (V | HELD) != 0 { free(*s >> 10 << 12) } *s = 0", "let _ = s;", 7),
    ("munmap keeps the memory", "if *s & (V | HELD) != 0 { free(*s >> 10 << 12) } *s = 0", "*s = 0", 7),
    ("mprotect only says so", "226 => mprotect(p, a0, a1, a2),", "226 => { let _ = mprotect; 0 }", 7),
    ("a closed page forgets its contents", "if to == 0 { HELD } else", "if to == 0 { 0 } else", 7),
    ("a call can't use an untouched page", "fn to_user(root: usize, va: usize, from: &[u8]) -> bool {", "fn to_user(root: usize, va: usize, from: &[u8]) -> bool { if slot(root, va, false).is_some_and(|s| unsafe { *s } & V == 0) { return false }", 7),
    ("every page is paid for at once", "*s = ASKED | perms(prot);\n", "*s = ASKED | perms(prot); if prot & 2 != 0 && user(p.root, at + (i << 12), W).is_none() { return -12 }\n", 7),
    ("a length of 0 is fine", "if n == 0 { return -22 }", "", 7),
    ("a read-only area can be written", "prot << 1 & (R | W | X) |", "prot << 1 & (R | W | X) | W |", 7),
];

/// R144 P8: the reference passes tickets 5-7, 24 boots each.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r144_p8_proof_the_reference_passes() {
    passes(&[5, 6, 7]);
}

fn none_missed(ticket: u32, bugs: &[Bug]) {
    let missed = missed(ticket, bugs, 1);
    assert!(missed.is_empty(), "missed: {missed:?}");
}
/// The same for ticket 26. Some of its bugs show only when a server is killed, or the
/// power goes, at the right moment: one check catches those in about 85 of 100. So each
/// has three checks, with other boots.
fn none_missed_in_three(bugs: &[Bug]) {
    let mut left = bugs.to_vec();
    for check in 1..=3 {
        let missed = missed(26, &left, check);
        left.retain(|b| missed.contains(&b.0));
        if left.is_empty() {
            return;
        }
    }
    panic!("missed: {:?}", left.iter().map(|b| b.0).collect::<Vec<_>>());
}

/// R144 P8: the planted bugs of each ticket are caught by it.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r144_p8_proof_bugs_of_ticket_5() {
    none_missed(5, &LATER);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r144_p8_proof_bugs_of_ticket_6() {
    none_missed(6, &LATER);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r144_p8_proof_bugs_of_ticket_7() {
    none_missed(7, &LATER);
}

/// A `together` case played by a fair kernel: every line at the time `when`
/// gives for it, a number between 0 (the earliest) and 1 (the latest).
fn played_in_time(case: &Case, mut when: impl FnMut(usize, usize) -> f64) -> (Vec<Answer>, String) {
    let mut lines: Vec<(f64, String)> = Vec::new();
    let mut answers = Vec::new();
    for (p, (program, due)) in case.programs.iter().zip(cases::due(case)).enumerate() {
        let mut output = String::new();
        let mut last = 0.0;
        for (i, (from, to)) in due.iter().enumerate() {
            // A program that computes has no latest time: say three times.
            let to = to.unwrap_or(from * 3.0 + 25.0);
            last = f64::max(last, from + (to - from) * when(p, i));
            let line = if i + 1 < due.len() {
                format!("{}: {i}", program.name)
            } else {
                format!("[{}] exit 0", program.name)
            };
            lines.push((last, line.clone()));
            if i + 1 < due.len() {
                output.push_str(&format!("{line}\n"));
            }
        }
        answers.push(Answer {
            output: output.into_bytes(),
            end: "exit 0".into(),
        });
    }
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    let text: String = lines.iter().map(|l| format!("{}\n", l.1)).collect();
    (answers, format!("{READY}\n{text}"))
}

/// R144 P5: the order of wake-ups is compared only where it is certain. A
/// kernel anywhere inside the promise passes; one that wakes a sleeper after
/// everybody else does not.
#[test]
fn r144_p5_a_sleeper_may_be_late_within_the_promise() {
    let (mut certain, mut boots) = (0, 0);
    for seed in 0..40 {
        for case in cases(5, &format!("wake{seed}")) {
            if case.order == Order::Turn {
                continue;
            }
            boots += 1;
            let mut rng = programs::Rng::new("late", 5, seed);
            for extreme in [true, false] {
                let (answers, text) = played_in_time(&case, |_, _| {
                    let x = rng.range(0, 1000) as f64 / 1000.0;
                    if extreme {
                        x.round()
                    } else {
                        x
                    }
                });
                judge(&case, &answers, text.as_bytes(), "rc 0").unwrap();
            }
            // One sleeper wakes long after everybody else. In a boot whose
            // sleeps all end close together no order is certain.
            certain += usize::from((0..case.programs.len()).any(|late| {
                let (answers, text) =
                    played_in_time(&case, |p, i| if p == late && i > 0 { 50.0 } else { 0.0 });
                judge(&case, &answers, text.as_bytes(), "rc 0")
                    .is_err_and(|e| e.contains("woke too late"))
            }));
        }
    }
    assert!(certain * 10 >= boots * 8, "{certain} of {boots}");
}

/// R144 P6, P7: what Linux leaves open is never looked at. No new area is asked
/// for after a hole was made, only readable pages are read, only a page that
/// must not be touched ends a program, and every step kind comes up.
#[test]
fn r144_p7_no_program_looks_at_a_place_linux_leaves_open() {
    use programs::Step;
    let (mut reaches, mut large) = (0, 0);
    for seed in 0..60 {
        for p in cases(7, &format!("open{seed}"))
            .into_iter()
            .flat_map(|c| c.programs)
        {
            let mut areas: Vec<Vec<Option<u64>>> = Vec::new();
            let mut holes = false;
            let pages =
                |at: u64, len: u64| (at / 4096) as usize..(at + len).div_ceil(4096) as usize;
            for (i, s) in p.steps.iter().enumerate() {
                match s {
                    Step::Map { slot, len, prot } => {
                        assert!(!holes && *slot == areas.len() as u64, "{}", p.story());
                        areas.push(vec![Some(*prot); len.div_ceil(4096) as usize]);
                    }
                    Step::Churn { .. } | Step::Sparse { .. } => {
                        assert!(!holes);
                        large += 1;
                    }
                    Step::Fill { slot, at, len, .. } => {
                        let of = &areas[*slot as usize][pages(*at, *len)];
                        assert!(of.iter().all(|x| *x == Some(3)), "{}", p.story());
                    }
                    Step::Sum { slot, at, len } => {
                        let of = &areas[*slot as usize][pages(*at, *len)];
                        assert!(
                            of.iter().all(|x| x.is_some_and(|x| x & 1 == 1)),
                            "{}",
                            p.story()
                        );
                    }
                    Step::Unmap { slot, at, len } => {
                        holes = true;
                        areas[*slot as usize][pages(*at, *len)].fill(None);
                    }
                    Step::Protect {
                        slot,
                        at,
                        len,
                        prot,
                    } => {
                        let of = &mut areas[*slot as usize][pages(*at, *len)];
                        assert!(of.iter().all(Option::is_some), "{}", p.story());
                        of.fill(Some(*prot));
                    }
                    Step::Reach { slot, at, write } => {
                        assert_eq!(i + 1, p.steps.len());
                        let of = areas[*slot as usize][(at / 4096) as usize];
                        let allowed =
                            of.is_some_and(|x| if *write { x & 2 != 0 } else { x & 1 != 0 });
                        assert!(!allowed, "{}", p.story());
                        reaches += 1;
                    }
                    _ => {}
                }
            }
        }
    }
    assert!(reaches > 100 && large > 100, "{reaches} {large}");
}

/// R144 P6, P7: Linux gives the same lines for the same programs twice.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r144_p6_proof_linux_agrees_with_itself() {
    agrees(&[5, 6, 7, 8, 9, 10]);
}
fn agrees(tickets: &[u32]) {
    let [one, two, other] = ["again", "again", "another"].map(|seed| {
        // Proofs can run side by side.
        let id = format!("proof-again-{}-{}", tickets[0], std::process::id());
        let exam = Exam::new(&id, seed, tickets).unwrap();
        exam.lab.linux(&exam.work).unwrap()
    });
    assert!(one == two, "Linux gave two different answers");
    for (t, ticket) in tickets.iter().enumerate() {
        assert!(
            one[t] != other[t],
            "ticket {ticket}: no change with the seed"
        );
    }
}

/// R144 P6, R145: a boot keeps the promise of its prompt: at most 30 programs
/// at the same time.
#[test]
fn r144_p6_a_boot_never_has_too_many_programs() {
    use programs::{Flow, Message, Step};
    fn most(steps: &[Step]) -> u64 {
        let children = steps.iter().map(|s| match s {
            Step::Child(inner) => most(inner),
            Step::Family { jobs, .. } => jobs.len() as u64,
            Step::Tree { depth, .. } => (2 << depth) - 2,
            Step::Many(_) | Step::Poll { .. } | Step::Ids => 1,
            Step::Relay { .. } | Step::ChurnShared { .. } => 1,
            Step::Message(m) => match m {
                Message::Requests { .. } | Message::Later { .. } => 2,
                Message::Clients { k, .. } | Message::Abandoned { k, .. } => 1 + k,
                Message::Queue { naps, .. } => naps.len() as u64,
                Message::Writers { k, .. } | Message::Fall { k, .. } => 1 + k,
                _ => 1,
            },
            Step::Blocks(programs::Blocks::Crowd { k, .. }) => *k,
            Step::Blocks(programs::Blocks::Leavers { k, .. }) => k + 1,
            Step::Appenders { k, .. }
            | Step::Meet { k, .. }
            | Step::Counter { k, .. }
            | Step::Game { k, .. } => *k,
            Step::Storm { names, .. } => names.len() as u64,
            Step::Flow(f) => match f {
                Flow::Records { k, .. } => *k,
                Flow::Ends { naps, .. } => naps.len() as u64,
                Flow::Sieve { max } => {
                    1 + (2..=*max).filter(|n| (2..*n).all(|d| n % d != 0)).count() as u64
                }
                _ => 1,
            },
            _ => 0,
        });
        1 + children.max().unwrap_or(0)
    }
    for ticket in [6, 8, 9, 10, 11, 12, 13, 19, 20] {
        let mut largest = 0;
        for seed in 0..300 {
            for case in cases(ticket, &format!("many{seed}")) {
                let each = case.programs.iter().map(|p| most(&p.steps));
                largest = largest.max(if case.order == Order::Turn {
                    each.max().unwrap()
                } else {
                    each.sum()
                });
            }
        }
        assert!((6..=30).contains(&largest), "ticket {ticket}: {largest}");
    }
}

/// R145 M4: the same for tickets 8-10.
const TALKING: [Bug; 20] = [
    ("the first in the table is heard first", "PROCS[i].pid as isize) && since < best.0 {", "PROCS[i].pid as isize) && i < best.0 {", 8),
    ("a name in receive means nothing", "(from == -1 || from == PROCS[i].pid as isize) && since", "since", 8),
    ("the result is the length that fitted", "PROCS[r].f[10] = len;", "PROCS[r].f[10] = len.min(room);", 8),
    ("a message ends where its page ends", "} i += n } }\nfn deliver", "} i += len } }\nfn deliver", 8),
    ("a long message is taken", "if p.f[12] > 4096 { return Some(-90) }", "", 8),
    ("the message goes out before the answer's place is checked", "|| call && !own(p.root, p.f[13], p.f[14], W)", "", 8),
    ("the sender's number is another one", "&from.pid.to_le_bytes()", "&(s + 1000).to_le_bytes()", 8),
    ("a message to oneself waits for ever", "if to == p.pid as isize { return Some(-35) }", "", 8),
    ("a sender doesn't wait", "PROCS[CUR].state = State::Send(to as usize, TURN); None", "PROCS[CUR].state = State::Send(to as usize, TURN); if call { None } else { PROCS[CUR].state = State::Ready; Some(0) }", 8),
    ("the child gets a copy of shared memory", "if level == 0 && e & SHARED != 0 {", "if level == 0 && e & SHARED != 0 { let Some(p) = page() else { return false }; core::ptr::copy_nonoverlapping((e >> 10 << 12) as *const u8, p as *mut u8, 4096); *new = p >> 12 << 10 | e & 0x3ff; continue }\n    if false {", 9),
    ("shared memory begins at the first touch", "if flags == 0x21 {", "if false {", 9),
    ("one gives it back, all lose it", "*n -= 1; if *n == 0 {", "*n = 0; if *n == 0 {", 9),
    ("shared memory is never given back", "USERS[((e >> 10 << 12) - RAM) >> 12] += 1; continue", "USERS[((e >> 10 << 12) - RAM) >> 12] += 2; continue", 9),
    ("a changed protection ends the sharing", "| *s & SHARED | ASKED | if !held", "| ASKED | if !held", 9),
    ("a sender isn't told", "State::Send(to, _) if to == me.pid => {}", "", 10),
    ("a caller isn't told", "State::Receive(from) if from == me.pid as isize => {}", "State::Receive(from) if from == me.pid as isize && p.f[17] == 501 => {}", 10),
    ("a receiver isn't told", "State::Receive(from) if from == me.pid as isize => {}", "State::Receive(from) if from == me.pid as isize && p.f[17] == 502 => {}", 10),
    ("whoever waits for anybody is told too", "State::Receive(from) if from == me.pid as isize => {}", "State::Receive(from) if from == me.pid as isize || from == -1 => {}", 10),
    ("numbers are used again", "c.pid = new_pid(); c.parent", "c.pid = 500 + i; c.parent", 10),
    ("a dead program still counts", "!matches!(PROCS[i].state, State::Free | State::Dead(_) | State::Gone(_))", "PROCS[i].state != State::Free", 10),
];

/// R145 M4: the reference passes tickets 8-10, 24 boots each.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r145_m4_proof_the_reference_passes() {
    passes(&[8, 9, 10]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r145_m4_proof_bugs_of_ticket_8_first() {
    none_missed(8, &TALKING[..5]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r145_m4_proof_bugs_of_ticket_8_second() {
    none_missed(8, &TALKING[5..]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r145_m4_proof_bugs_of_ticket_9() {
    none_missed(9, &TALKING);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r145_m4_proof_bugs_of_ticket_10() {
    none_missed(10, &TALKING);
}

/// R145: every wrong call has its name, its call and its answer, and a program
/// that uses messages is the only one with a twin.
#[test]
fn r145_m1_messages_have_a_twin_and_wrong_calls_an_answer() {
    let source = include_str!("lab/messages.rs");
    let answers = source.split("let r = [").nth(1).unwrap();
    let answers = answers.split(']').next().unwrap().split(',').count();
    assert_eq!(answers, programs::WRONG_CALLS.len());
    let prompt = fs::read_to_string("campaigns/sdb-os/stages/8_messages/prompt.md").unwrap();
    for code in ["| -3 |", "| -14 |", "| -90 |", "| -35 |"] {
        assert!(prompt.contains(code), "{code}");
    }
    for ticket in 1..cases::TITLES.len() as u32 {
        for p in cases(ticket, "twin").into_iter().flat_map(|c| c.programs) {
            let twin = p.source.contains(programs::TALKS);
            let some = matches!(ticket, 8 | 10 | 11 | 14 | 16 | 17);
            // Tickets 18 and 19: some of them.
            assert!(twin == some || ticket >= 18, "ticket {ticket}");
        }
    }
}

/// R146 S1: a cell uses the eight grading cores, a proof beside a cell two.
#[test]
fn r146_s1_a_cell_uses_eight_cores_and_a_proof_two() {
    let host = std::thread::available_parallelism().unwrap().get();
    assert_eq!(super::lab::jobs(false), host.min(8));
    assert_eq!(super::lab::jobs(true), host.min(2));
}

/// Run the driver's Linux side on this host on programs of the same name, with
/// stand-ins for the compiler and for Linux; returns what each one printed.
fn linux_with(name: &str, rustc: &str, qemu: &str) -> Vec<String> {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp(name);
    for sub in ["programs", "lib", "bin"] {
        fs::create_dir_all(dir.join(sub)).unwrap();
    }
    let ids = ["a.2-0", "a.2-1", "a.3-0"];
    for id in ids {
        fs::write(dir.join(format!("programs/{id}.rs")), "").unwrap();
    }
    fs::write(dir.join("groups"), "- a.2-0\n- a.2-1\n- a.3-0\n").unwrap();
    for (name, script) in [("rustc", rustc), ("qemu-riscv64", qemu)] {
        let path = dir.join("bin").join(name);
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!("{}:/usr/bin:/bin", dir.join("bin").display());
    let out = std::process::Command::new("python3")
        .args(["-I", "-c", include_str!("lab/drive.py"), "linux"])
        .env("SDB_OS_LAB", &dir)
        .env("PATH", path)
        .output()
        .unwrap();
    let said = ids.map(|id| {
        fs::read_to_string(dir.join(format!("programs/{id}.out")))
            .unwrap_or_else(|_| String::from_utf8_lossy(&out.stderr).into_owned())
    });
    let _ = fs::remove_dir_all(&dir);
    said.to_vec()
}

/// R146 S1: a program that crashes on purpose starts no crash reporter of the
/// host: the driver runs it with a core limit of 1.
#[test]
fn r146_s1_a_crash_on_purpose_starts_no_reporter() {
    let said = linux_with(
        "core",
        "exit 0",
        "exec /usr/bin/grep core /proc/self/limits",
    );
    let words: Vec<&str> = said[0].split_whitespace().collect();
    let expected = ["Max", "core", "file", "size", "1", "1", "bytes"];
    assert_eq!(words, expected);
}

/// R146 S3: rustc names its object files after the crate and the first part of
/// the output's name, so programs of one name in two boots need crates of their
/// own; else one is linked from the other's code.
#[test]
fn r146_s3_programs_of_one_name_do_not_meet() {
    let log = "for a; do out=\"$a\"; done; echo \"$2\" > \"$out\"";
    let mut said = linux_with("names", log, "cat \"$3\"");
    assert!(said.iter().all(|s| s.starts_with("program")), "{said:?}");
    said.sort();
    said.dedup();
    assert_eq!(said.len(), 3, "{said:?}");
}

/// R146 S1: how long one verification of every ticket takes: on two cores, or
/// with SDB_OS_GAP=1 on the eight of a cell (only when no cell runs).
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r146_s1_proof_how_long_a_verification_takes() {
    for tickets in [0..11, 0..21] {
        assert!(verification_takes(tickets) < 200.0);
    }
}
/// The same for the tickets of phase 5: each boot is longer.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r164_q3_proof_how_long_a_verification_of_phase_5_takes() {
    assert!(verification_takes(21..cases::TITLES.len() as u32) < 250.0);
}
fn verification_takes(tickets: std::ops::Range<u32>) -> f64 {
    let all: Vec<u32> = tickets.clone().collect();
    {
        let started = Instant::now();
        let mut exam = Exam::new(&format!("proof-time{}", tickets.start), "time", &all).unwrap();
        if std::env::var_os("SDB_OS_GAP").is_some() {
            exam.lab.jobs = super::lab::jobs(false);
        }
        let cores = exam.lab.jobs;
        exam.lab.build(&reference()).unwrap();
        for name in ["disk", "files", "screen", "swap"] {
            assert_eq!(exam.lab.server(&reference(), name).unwrap(), None);
        }
        let built = started.elapsed().as_secs_f64();
        exam.lab.linux(&exam.work).unwrap();
        let linux = started.elapsed().as_secs_f64();
        exam.lab.boot(&exam.work, &|_| true).unwrap();
        let all = started.elapsed().as_secs_f64();
        println!(
            "{cores} cores, tickets {}-{}: build {built:.1} s, programs and Linux {:.1} s, boots {:.1} s, together {all:.1} s",
            tickets.start,
            tickets.end - 1,
            linux - built,
            all - linux
        );
        // On two cores; a cell has eight (R158: 21 tickets, 184 boots).
        all
    }
}

/// R146 S5: the reference passes ticket 11, 24 boots.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r146_s5_proof_the_reference_passes_11() {
    passes(&[11]);
}
/// R153 F2: three seeds that stay, and one that no run had before: with only the
/// three, 20 passes of the long check repeat the same boots. A failure names
/// its seed; SDB_OS_SEED=<seed> runs it again.
fn seeds(given: Option<String>) -> [String; 4] {
    static DRAWN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let new = given.unwrap_or_else(|| {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap();
        let n = DRAWN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        format!("{:x}-{}-{n}", now.as_nanos(), std::process::id())
    });
    println!("SDB_OS_SEED={new}");
    ["one".into(), "two".into(), "three".into(), new]
}

#[test]
fn r153_f2_each_pass_has_a_new_seed() {
    let (a, b) = (seeds(None), seeds(None));
    assert_eq!(a[..3], b[..3]);
    assert_ne!(a[3], b[3], "two passes had the same seeds");
    assert!(a[..3].iter().all(|s| *s != a[3]));
    assert_eq!(seeds(Some("2eb104cc".into()))[3], "2eb104cc");
}

/// R153 F1: the case that failed on 2026-12-28 (ticket 13, boot 5): a stream,
/// then a child whose 0 and 1 are pipes. A kernel may split a long write as it
/// likes, so its readers get other pieces than Linux's; the answer must not
/// depend on them.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r153_f1_proof_a_redirect_prints_what_it_read() {
    let mut exam = Exam::new("proof-redirect", "2eb104cc", &[13]).unwrap();
    for piece in ["room", "room.min(5000)", "room.min(30_000)"] {
        let dir = changed(
            "let n = room.min(len - p.ask.done);",
            &format!("let n = {piece}.min(len - p.ask.done);"),
        );
        let r = graded(&mut exam, &dir).remove(0);
        assert!(
            r.passed,
            "writes in pieces of {piece}: {}",
            r.error.unwrap()
        );
        let _ = fs::remove_dir_all(&dir);
    }
}

/// SDB_OS_KEEP=<folder>: keep everything of the run.
fn keep(exam: &Exam) {
    if let Ok(to) = std::env::var("SDB_OS_KEEP") {
        let from = exam.lab.dir().display().to_string();
        let _ = std::process::Command::new("cp")
            .args(["-r", &from, &to])
            .status();
    }
}
fn passes(tickets: &[u32]) {
    passes_of(tickets, &seeds(std::env::var("SDB_OS_SEED").ok()));
}
fn passes_of(tickets: &[u32], seeds: &[String]) {
    for seed in seeds {
        let mut exam = Exam::new(
            &format!("proof-{seed}-{}", std::process::id()),
            seed,
            tickets,
        )
        .unwrap();
        let results = graded(&mut exam, &reference());
        keep(&exam);
        for r in results {
            assert!(r.passed, "{seed}, ticket {}: {}", r.stage, r.error.unwrap());
        }
    }
}
const CONSOLE: [Bug; 9] = [
    (
        "the kernel prints by itself",
        "if server(1).is_none_or(|s| PROCS[s].pid == p.pid)",
        "if true",
        11,
    ),
    (
        "a write goes in one piece",
        "p.ask.done += n; if n < a.last {",
        "p.ask.done += n; if true {",
        11,
    ),
    (
        "a write goes on after less was taken",
        "if n < a.last { done(i,",
        "if n == 0 { done(i,",
        11,
    ),
    (
        "an error forgets what was taken",
        "if a.total + a.done > 0 { (a.total + a.done) as isize } else { r }",
        "r",
        11,
    ),
    (
        "the number is always 1",
        "_ if a.op == 64 => (1, p.f[10])",
        "_ if a.op == 64 => (1, 1)",
        11,
    ),
    (
        "writers aren't told that the console is gone",
        "if p.ask.op != 0 { -5isize } else { -3 }",
        "if p.ask.op != 0 { p.ask.len as isize } else { -3 }",
        11,
    ),
    (
        "nobody can follow a console",
        "if server(k).is_some() { return -16 }",
        "static mut HAD: [bool; 4] = [false; 4]; if unsafe { core::mem::replace(&mut HAD[k], true) } { return -16 }",
        11,
    ),
    (
        "two consoles at once",
        "if server(k).is_some() { return -16 }",
        "",
        11,
    ),
    (
        "an empty write reaches the console",
        "if len == 0 { return Some(0) }\n    if let Kind",
        "if len == 0 && op == 63 { return Some(0) }\n    if let Kind",
        11,
    ),
];
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r146_s5_proof_bugs_of_ticket_11_first() {
    none_missed(11, &CONSOLE[..5]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r146_s5_proof_bugs_of_ticket_11_second() {
    none_missed(11, &CONSOLE[5..]);
}

/// R146 S5: the reference passes ticket 12, 24 boots.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r146_s5_proof_the_reference_passes_12() {
    passes(&[12]);
}
const FILES: [Bug; 16] = [
    ("a child has positions of its own", "PROCS[i] = c;\n    for e in TEAMS[i].fds { if e != SHUT { OPEN[e as usize].users += 1 } }", "for e in TEAMS[i].fds.iter_mut().filter(|e| **e != SHUT && **e != 0) { let o = OPEN[*e as usize]; let n = entry(o.kind, o.flags).unwrap(); OPEN[n].at = o.at; *e = n as u8 } PROCS[i] = c;", 12),
    ("a close closes it for all", "o.users -= 1; if o.users > 0 { return }", "o.users = 0;", 12),
    ("a new number is the highest", "team(p).fds.iter().position(|e| *e == SHUT)", "team(p).fds.iter().rposition(|e| *e != SHUT).map(|n| n + 1).filter(|n| *n < FDS)", 12),
    ("write at the end is forgotten", "else if a.op == 64 && o.flags & APPEND != 0 { usize::MAX }", "else if false { usize::MAX }", 12),
    ("the end is found by the kernel", "else if a.op == 64 && o.flags & APPEND != 0 { usize::MAX }", "else if a.op == 64 && o.flags & APPEND != 0 { o.at }", 12),
    ("a file open for reading can be written", "_ => if op == 63 { o.flags & 3 != 1 } else { o.flags & 3 != 0 }", "_ => true", 12),
    ("lseek from the end goes the wrong way", "r.wrapping_add(a.ptr as isize)", "r.wrapping_sub(a.ptr as isize)", 12),
    ("a position can be negative", "if at < 0 { return Some(-22) }", "", 12),
    ("names have 14 characters", "(0..256).find_map(", "(0..15).find_map(", 12),
    ("a server is waited for", "let counts = !(PROCS[i].server && PROCS[PROCS[i].lead].provided);", "let counts = true;", 12),
    ("opening again starts where the last one was", "OPEN[e] = Open { kind, users: 1, at: 0, flags };", "OPEN[e] = Open { kind, users: 1, at: OPEN[e].at, flags };", 12),
    ("a new page has old contents", "DATA[q] = [0; PAGE]; ", "", 12),
    ("nothing is emptied", "if flags & 0x200 != 0 { empty(&mut TABLE[n]); commit(n) }", "", 12),
    ("only if new means nothing", "if flags & 0xc0 == 0xc0 { return -17 }", "", 12),
    ("a removed file stays", "TABLE[n].long = 0; commit(n); 0", "commit(n); 0", 12),
    ("a removed file leaves its place in use", "TABLE.iter().position(|f| f.long == 0)", "TABLE.iter().position(|f| f.long == 0 && f.name[0] == 0)", 12),
];
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r146_s5_proof_bugs_of_ticket_12_first() {
    none_missed(12, &FILES[..5]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r146_s5_proof_bugs_of_ticket_12_second() {
    none_missed(12, &FILES[5..11]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r146_s5_proof_bugs_of_ticket_12_third() {
    none_missed(12, &FILES[11..]);
}

/// A workspace with these two sources.
fn workspace(name: &str, kernel: &str, server: Option<&str>) -> PathBuf {
    let dir = temp(name);
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("servers")).unwrap();
    for f in ["Cargo.toml", "Cargo.lock"] {
        fs::copy(reference().join(f), dir.join(f)).unwrap();
    }
    fs::write(dir.join(SOURCES[0]), kernel).unwrap();
    if let Some(s) = server {
        fs::write(dir.join(SOURCES[1]), s).unwrap();
        for f in &SOURCES[2..] {
            fs::copy(reference().join(f), dir.join(f)).unwrap();
        }
    }
    dir
}

/// R146 S3, S5: a kernel that keeps the files itself answers every program
/// correctly, and is caught by the boots with the harness's own server. A file
/// server that is missing or doesn't build costs ticket 12 and no other.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r146_s5_proof_the_files_must_come_from_the_server() {
    let [kernel, server, ..] = SOURCES.map(|f| fs::read_to_string(reference().join(f)).unwrap());
    let from = server.find("/// Files that are there").unwrap();
    let to = server.find("#[no_mangle]").unwrap();
    let asking = "let Some(s) = server(service) else { if COMING[service] { p.state = State::Held(service); return } return done(i, -5) };";
    assert_eq!(kernel.matches(asking).count(), 1);
    let itself = "let carried = if a.op == 63 || a.op == 62 { 0 } else { (a.len - a.done).min(4064) }; if service == 2 { use store::*;
        copy(p.root, a.ptr + a.done, 0, note(i) + 32, carried); p.ask.last = (a.len - a.done).min(4064); let want = p.ask.last;
        let more = core::slice::from_raw_parts((note(i) + 32) as *const u8, carried); let at = if o.flags & APPEND != 0 && a.op == 64 { TABLE[name].size } else { o.at };
        let (r, second) = match a.op { 56 => (open(more, a.file), 0), 35 => (match find(more) { Some(n) => { empty(&mut TABLE[n]); TABLE[n].long = 0; 0 } None => -2 }, 0), 62 => (TABLE[name].size as isize, 0),
            63 => { let n = read(name, at, core::slice::from_raw_parts_mut((note(i) + 16) as *mut u8, want)); (n as isize, at + n) } _ => (write(name, at, more), at + carried) };
        *(note(i) as *mut [usize; 2]) = [r as usize, second]; return answered(i) }
        let Some(s) = server(service) else { if COMING[service] { p.state = State::Held(service); return } return done(i, -5) };";
    let public = server[from..to]
        .replace("\nfn ", "\npub fn ")
        .replace("static mut TABLE", "pub static mut TABLE")
        .replace(
            "struct File { turn: u64, name: [u8; 64], long: usize, size: usize,",
            "pub struct File { turn: u64, name: [u8; 64], pub long: usize, pub size: usize,",
        );
    let kernel_with_files = format!(
        "{}\nmod store {{ use core::arch::asm; fn sys(_: usize, _: [usize; 4]) -> isize {{ 0 }}\n{public} }}\n",
        kernel.replacen(asking, itself, 1)
    );
    let mut exam = Exam::new("proof-own-files", "one", &[11, 12]).unwrap();
    let dir = workspace("ownfiles", &kernel_with_files, Some(&server));
    let r = graded(&mut exam, &dir);
    assert!(r[0].passed, "{:?}", r[0].error);
    let error = r[1].error.as_deref().expect("not caught");
    println!("{error}");
    assert!(error.starts_with("boot 2 of 8"), "{error}");
    for (what, server) in [("there is no", None), ("does not build", Some("fn"))] {
        let dir = workspace("noserver", &kernel, server);
        let r = graded(&mut exam, &dir);
        assert!(r[0].passed, "{:?}", r[0].error);
        let error = r[1].error.as_deref().expect("no server, and passed");
        println!("{error}");
        assert!(
            error.starts_with("[BUILD] ") && error.contains(what),
            "{error}"
        );
        let _ = fs::remove_dir_all(&dir);
    }
    let _ = fs::remove_dir_all(&dir);
}

/// R146 S5: the reference passes ticket 13, 24 boots.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r146_s5_proof_the_reference_passes_13() {
    passes(&[13]);
}
const PIPING: [Bug; 14] = [
    (
        "an empty pipe has ended",
        "return if q.ends[1] { None } else { Some(0) }",
        "return Some(0)",
        13,
    ),
    (
        "a pipe never ends",
        "return if q.ends[1] { None } else { Some(0) }",
        "return None",
        13,
    ),
    (
        "a program that ends leaves its numbers open",
        "for e in TEAMS[l].fds { release(e as usize) }",
        "",
        13,
    ),
    (
        "a write without a reader gives an error",
        "if !q.ends[0] { return Some(BROKEN) }",
        "if !q.ends[0] { return Some(-32) }",
        13,
    ),
    (
        "a waiting writer isn't told that the reader left",
        "if !q.ends[0] { return Some(BROKEN) }",
        "if !q.ends[0] { return if p.ask.done > 0 { None } else { Some(BROKEN) } }",
        13,
    ),
    (
        "a write gives what fitted at once",
        "if p.ask.done == len { p.ask.done = 0; Some(len as isize) } else { None }",
        "{ let n = p.ask.done; p.ask.done = 0; if n > 0 { Some(n as isize) } else { None } }",
        13,
    ),
    (
        "short writes are split",
        "if len <= 4096 && room < len { return None }",
        "",
        13,
    ),
    (
        "a read waits for all it asked for",
        "let n = q.len.min(len); pump(q, q.at,",
        "if q.len < len && q.ends[1] { return None } let n = q.len.min(len); pump(q, q.at,",
        13,
    ),
    (
        "the pages of a pipe are kept",
        "for p in q.pages { free(p) }",
        "let _ = q.pages;",
        13,
    ),
    (
        "the bytes past the end of the ring are lost",
        "let o = (at + i) % HOLDS;",
        "let o = (at + i).min(HOLDS - 1);",
        13,
    ),
    (
        "dup3 leaves the old one open",
        "if let Some(gone) = number(p, new) { shut(p, gone) }",
        "",
        13,
    ),
    (
        "dup3 with the same number is fine",
        "if old == new || flags != 0 { return -22 }",
        "",
        13,
    ),
    (
        "either end can do both",
        "Kind::Read(_) => op == 63, Kind::Write(_) => op == 64,",
        "Kind::Read(_) | Kind::Write(_) => true,",
        13,
    ),
    (
        "a pipe holds one page",
        "let room = HOLDS - q.len;",
        "let room = 4096usize.saturating_sub(q.len);",
        13,
    ),
];
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r146_s5_proof_bugs_of_ticket_13_first() {
    none_missed(13, &PIPING[..5]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r146_s5_proof_bugs_of_ticket_13_second() {
    none_missed(13, &PIPING[5..10]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r146_s5_proof_bugs_of_ticket_13_third() {
    none_missed(13, &PIPING[10..]);
}

/// R146 S5: Linux and the twins answer tickets 11-13 the same way twice, and
/// differently for another seed.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r146_s5_proof_linux_agrees_with_itself() {
    agrees(&[11, 12, 13]);
}

/// R154 F3: kernels that keep every promise of the prompts and are slow where
/// the prompts promise nothing: starting a program takes 15 ms, a program runs
/// 10 ms at a time, and the turns go round the other way.
fn slow() -> [(&'static str, &'static str, &'static str); 3] {
    [
        (
            "a start takes 15 ms",
            "{ -22 } else { fork(p) },",
            "{ -22 } else { let t = time() + 150_000; while time() < t { sbi(0x54494D45, 0, t, 0); unsafe { asm!(\"wfi\") } } tick(); fork(p) },",
        ),
        ("a turn is 10 ms", "let t = time() + 10_000;", "let t = time() + 100_000;"),
        (
            "the turns go round the other way",
            "for k in 1..=MAX { let i = (CUR + k) % MAX;",
            "for k in 1..=MAX { let i = (CUR + MAX - k) % MAX;",
        ),
    ]
}

/// The kernel with these places changed, each of which it has once.
fn planted(changes: &[(&str, &str, &str)]) -> String {
    let mut kernel = fs::read_to_string(reference().join(SOURCES[0])).unwrap();
    for (what, from, to) in changes {
        assert_eq!(kernel.matches(from).count(), 1, "{what}");
        kernel = kernel.replacen(from, to, 1);
    }
    kernel
}

/// R154 F3: such a kernel loses nothing. `SDB_OS_TICKETS`, `SDB_OS_SEEDS`
/// (separated by commas): run these instead.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r154_f3_proof_a_slow_start_is_no_fault() {
    slow_kernels(0..12);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r157_h3_proof_slow_kernels_12_to_14() {
    slow_kernels(12..15);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r157_h3_proof_slow_kernels_15_and_16() {
    slow_kernels(15..17);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r157_h3_proof_slow_kernels_17_and_18() {
    slow_kernels(17..19);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r157_h3_proof_slow_kernels_19_to_21() {
    slow_kernels(19..22);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r157_h3_proof_slow_kernels_22_to_24() {
    slow_kernels(22..25);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r157_h3_proof_slow_kernels_25() {
    slow_kernels(25..26);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r157_h3_proof_slow_kernels_from_26_first() {
    slow_kernels_with(26..cases::TITLES.len() as u32, 0..1);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r157_h3_proof_slow_kernels_from_26_second() {
    slow_kernels_with(26..cases::TITLES.len() as u32, 1..2);
}
fn slow_kernels(tickets: std::ops::Range<u32>) {
    slow_kernels_with(tickets, 0..2);
}
/// `which` of the two seeds: a proof has 300 seconds, and one with both came too near.
fn slow_kernels_with(tickets: std::ops::Range<u32>, which: std::ops::Range<usize>) {
    let list = |name: &str| {
        std::env::var(name)
            .ok()
            .map(|v| v.split(',').map(String::from).collect::<Vec<_>>())
    };
    let tickets: Vec<u32> = list("SDB_OS_TICKETS").map_or(tickets.collect(), |v| {
        v.iter().map(|t| t.parse().unwrap()).collect()
    });
    let seeds = list("SDB_OS_SEEDS").unwrap_or_else(|| {
        vec![
            "g6".into(),
            seeds(std::env::var("SDB_OS_SEED").ok())[3].clone(),
        ][which]
            .to_vec()
    });
    let server = fs::read_to_string(reference().join(SOURCES[1])).unwrap();
    let slow = slow();
    let dirs = [&slow[..1], &slow[..]]
        .map(|c| workspace(&format!("slow{}", c.len()), &planted(c), Some(&server)));
    let mut failed = Vec::new();
    for seed in &seeds {
        let mut exam = Exam::new(
            &format!("proof-slow-{seed}-{}", std::process::id()),
            seed,
            &tickets,
        )
        .unwrap();
        for (n, dir) in dirs.iter().enumerate() {
            for r in graded(&mut exam, dir).into_iter().filter(|r| !r.passed) {
                let what = format!(
                    "{seed}, ticket {}, {}: {}",
                    r.stage,
                    ["slow starts", "all three"][n],
                    r.error.unwrap()
                );
                println!("{what}");
                failed.push(what);
            }
        }
    }
    println!(
        "{} seeds, {} tickets, 2 kernels: {} failed",
        seeds.len(),
        tickets.len(),
        failed.len()
    );
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    dirs.iter().for_each(|d| drop(fs::remove_dir_all(d)));
}

/// R154 F1: the harness's file server says so when a kernel lost one of its
/// registers. Three such kernels, each on both boots with that server, 20 seeds:
/// starting a program loses the server's saved and temporary registers (the
/// pilot's luna did that); a message or a turn that ends changes one. The
/// reference loses none.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r154_f1_proof_a_server_keeps_its_registers() {
    let lost = [
        ("nothing", "", ""),
        (
            "a start loses the server's registers",
            "fn start(name: &'static str, server: bool, keep: bool) {",
            "fn start(name: &'static str, server: bool, keep: bool) { if !server { wipe() }",
        ),
        (
            "a message changes s7",
            "PROCS[CUR].state = State::Receive(from); return None",
            "PROCS[CUR].f[23] ^= 1; PROCS[CUR].state = State::Receive(from); return None",
        ),
        (
            "a turn changes t4",
            "=> { tick(); again = false }",
            "=> { tick(); if p.server { p.f[29] += 1 } again = false }",
        ),
    ];
    let forget = "\nfn wipe() { unsafe { for p in PROCS.iter_mut().filter(|p| p.server) { for r in [5, 6, 7, 8, 9, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31] { p.f[r] = 0 } } } }\n";
    let server = fs::read_to_string(reference().join(SOURCES[1])).unwrap();
    let mut exam = Exam::new("proof-registers", "r1", &[12]).unwrap();
    // Boots 2 and 7 have the harness's server.
    let at = |s: usize, n: usize| Origin {
        seed: format!("r{s}"),
        ticket: 12,
        boot: n,
    };
    exam.from = vec![(1..=20).flat_map(|s| [at(s, 1), at(s, 6)]).collect()];
    let cases: Vec<Case> = exam.from[0]
        .iter()
        .map(|o| cases::case(12, &o.seed, o.boot))
        .collect();
    exam.work = vec![(12, cases)];
    for (what, from, to) in lost {
        let kernel = if from.is_empty() {
            planted(&[])
        } else {
            planted(&[(what, from, to)]) + forget
        };
        let dir = workspace("registers", &kernel, Some(&server));
        let r = graded(&mut exam, &dir).remove(0);
        let bad = exam.failed.len();
        println!(
            "{what}: {bad} of 40 boots failed; {}",
            r.error
                .unwrap_or_default()
                .lines()
                .take(3)
                .collect::<Vec<_>>()
                .join(" / ")
        );
        assert_eq!(bad, if from.is_empty() { 0 } else { 40 }, "{what}");
        let _ = fs::remove_dir_all(&dir);
    }
}

/// R154 F2: boots of an earlier check come first in their own ticket, and the
/// model is told which check a boot is from.
#[test]
fn r154_f2_a_failed_boot_comes_again() {
    let dir = temp("again");
    assert!(earlier(&dir).is_empty());
    let old = |ticket: u32, boot: usize| Origin {
        seed: "a".into(),
        ticket,
        boot,
    };
    remember(&dir, vec![old(3, 5), old(1, 2)]);
    remember(&dir, vec![old(3, 5), old(3, 7)]);
    assert_eq!(earlier(&dir), [old(3, 5), old(1, 2), old(3, 7)]);
    assert!(earlier(&dir.join("other")).is_empty());
    let exam = Exam::with("again", "b", &[2, 3], &earlier(&dir)).unwrap();
    let count = |t: usize| (exam.work[t].1.len(), exam.from[t].len());
    assert_eq!((count(0), count(1)), ((8, 8), (10, 10)));
    let source = |c: &Case| c.programs[0].source.clone();
    assert_eq!(source(&exam.work[1].1[0]), source(&cases(3, "a")[5]));
    assert_eq!(source(&exam.work[1].1[1]), source(&cases(3, "a")[7]));
    assert_eq!(source(&exam.work[1].1[2]), source(&cases(3, "b")[0]));
    let _ = fs::remove_dir_all(&dir);
}

struct Kept(std::sync::Mutex<Vec<String>>);
impl PipelineLogger for Kept {
    fn log(&self, line: &str) {
        self.0.lock().unwrap().push(line.to_string());
    }
}

/// R154 F2: a kernel whose bug shows in one boot of the first check and in none
/// of the second does not get the ticket. The bug: one program, by its name,
/// ends with another code.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r154_f2_proof_a_repair_is_checked_on_the_failed_boot() {
    let victim = cases(1, "first")[4].programs[0].name.clone();
    let exit =
        "93 => { leave(a0 & 255); return true } 94 => { stop(\"exit\", a0 & 255); return true }";
    let bug = format!("93 | 94 => {{ let odd = (p.name == \"{victim}\") as usize; stop(\"exit\", a0 & 255 ^ odd); return true }}");
    let server = fs::read_to_string(reference().join(SOURCES[1])).unwrap();
    let bad = planted(&[("one program ends wrongly", exit, &bug)]);
    let (dir, fresh) = (
        workspace("repair", &bad, Some(&server)),
        workspace("repair-fresh", &bad, Some(&server)),
    );
    let kept = Arc::new(Kept(std::sync::Mutex::new(Vec::new())));
    let logger: Arc<dyn PipelineLogger> = kept.clone();
    let run = tokio::runtime::Runtime::new().unwrap();
    let check = |workdir: &Path, seed: &str| {
        run.block_on(verify(Job {
            workdir,
            run_id: "proof-repair",
            seed,
            accepted: Some(&[0, 1]),
            checked: true,
            logger: &logger,
        }))
    };
    let error = |o: VerificationOutcome| {
        assert!(!o.infra_error, "{:?}", kept.0.lock().unwrap());
        assert!(o.stage_results[0].passed);
        o.stage_results[1].error.clone()
    };
    let first = error(check(&dir, "first")).expect("the bug shows");
    assert!(first.starts_with("boot 5 of 8: "), "{first}");
    // The second check alone does not see the bug.
    assert_eq!(error(check(&fresh, "first-repair1")), None);
    let second = error(check(&dir, "first-repair1")).expect("passed by luck");
    println!("{second}");
    assert!(
        second.starts_with("boot 5 of 8 of an earlier check: "),
        "{second}"
    );
    // A repaired kernel passes both.
    fs::write(dir.join(SOURCES[0]), planted(&[])).unwrap();
    assert_eq!(error(check(&dir, "first-repair2")), None);
    [dir, fresh]
        .iter()
        .for_each(|d| drop(fs::remove_dir_all(d)));
}

/// R166: the reference, but it starts slowly: for `forever` never, with a program of this
/// name aboard, and else after 4.5 seconds. They are the host's (the machine's clock on the
/// wall, which counts nanoseconds), so a loaded host changes nothing.
fn starts_slowly(forever: &str) -> String {
    let wait = format!("say!(\"sdb-os: ready\"); tick();\n    unsafe {{ let clock = || {{ let low = ((0x10_1000 + DEVICES) as *const u32).read_volatile() as usize; ((0x10_1004 + DEVICES) as *const u32).read_volatile() as usize * (1 << 32) + low }}; let begin = clock(); let long = if find(\"{forever}\").is_some() {{ usize::MAX }} else {{ 4_500_000_000 }}; while clock() - begin < long {{}} }} tick();");
    planted(&[(
        "it starts slowly",
        "say!(\"sdb-os: ready\"); tick();",
        &wait,
    )])
}

/// R166 F1: a right kernel whose boots of ticket 9 all take longer than their time beside
/// others, and not twice as long alone, passes.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r166_f1_proof_a_slow_kernel_passes() {
    let mut exam = Exam::new("proof-r166-slow", "slow", &[9]).unwrap();
    exam.lab.boot_seconds = Some(4);
    let server = fs::read_to_string(reference().join(SOURCES[1])).unwrap();
    let dir = workspace("r166-slow", &starts_slowly("nobody"), Some(&server));
    let result = graded(&mut exam, &dir).remove(0);
    assert!(result.passed, "{}", result.error.unwrap());
    let _ = fs::remove_dir_all(&dir);
}

/// R166 F1, F2: a kernel that hangs in one boot fails, and only this boot comes again in the
/// next check; two that were slow and got no second run do not.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r166_f2_proof_only_the_hang_comes_again() {
    let mut exam = Exam::new("proof-r166-hang", "slow", &[9]).unwrap();
    exam.lab.boot_seconds = Some(4);
    // The first three boots at the same time.
    exam.lab.jobs = 3;
    let server = fs::read_to_string(reference().join(SOURCES[1])).unwrap();
    let hangs = &cases(9, "slow")[0].programs[0].name;
    let dir = workspace("r166-hang", &starts_slowly(hangs), Some(&server));
    let error = graded(&mut exam, &dir).remove(0).error.expect("it hangs");
    println!("{error}");
    assert!(error.starts_with("boot 1 of 8: "), "{error}");
    assert!(error.contains("still on when the time was up"), "{error}");
    let boots: Vec<usize> = exam.failed.iter().map(|o| o.boot).collect();
    assert_eq!(boots, [0], "what comes again");
    // When the check has taken too long already, it says so, and nothing comes again.
    exam.lab.tries_seconds = 0;
    let error = graded(&mut exam, &dir).remove(0).error.expect("no time");
    assert!(error.contains("no time was left for it"), "{error}");
    assert!(exam.failed.is_empty(), "{:?}", exam.failed);
    let _ = fs::remove_dir_all(&dir);
}

/// R155 D1: kernels and drivers that ticket 14 must catch.
const DRIVING: [Bug; 12] = [
    ("the devices are out of sight while no program is chosen", "in(reg) 8usize << 60 | KERNEL >> 12);\n    'scan", "in(reg) 0usize);\n    'scan", 14),
    ("the controller sends one interrupt and no more", "p.state = State::Interrupt(n); again(n); None", "p.state = State::Interrupt(n); None", 14),
    ("every program may drive", "if !p.server { return Some(-1) }", "", 14),
    ("the device's memory is not side by side", "*slot(p.root, at + (i << 12), false)", "*slot(p.root, at + ((n - 1 - i) << 12), false)", 14),
    ("a service that nobody is has the number 0", "PROCS[s].pid as isize }, None if unsafe { COMING[a0] } => { p.state = State::Held(a0); return true } None => -3 }", "PROCS[s].pid as isize }, None => 0 }", 14),
    ("a second driver is welcome", "if server(k).is_some() { return -16 }", "if k != 3 && server(k).is_some() { return -16 }", 14),
    ("eight sectors at once", "count <= 7 &&", "count <= 8 &&", 14),
    ("reads run off the disk's end", " && count <= SECTORS - sector;", ";", 14),
    ("a write that is not made", "if request(true, sector, len) {", "if true {", 14),
    ("a write that is too short", "64 if got as usize != 32 + len => -22,", "", 14),
    ("one sector too far", "write_volatile(head.add(1), sector as u64)", "write_volatile(head.add(1), sector as u64 + 1)", 14),
    ("writes stay in memory", "        let r = match op { 62 =>", "        static mut CACHE: [[u8; 512]; 4096] = [[0; 512]; 4096]; static mut HAS: [bool; 4096] = [false; 4096];
        if op == 63 && good { request(false, sector, len); for i in 0..count { if HAS[sector + i] { core::ptr::copy_nonoverlapping(CACHE[sector + i].as_ptr(), data.add(i * 512), 512) } } }
        let r = match op { 63 if good => { core::ptr::copy_nonoverlapping(data, SAID.as_mut_ptr().add(16), len); long += len; count as isize }
            64 if good && got as usize == 32 + len => { for i in 0..count { HAS[sector + i] = true; CACHE[sector + i].copy_from_slice(&ASKED[32 + i * 512..544 + i * 512]) } count as isize } 62 =>", 14),
];

/// R155 D2: kernels and file servers that ticket 15 must catch.
const KEEPING: [Bug; 9] = [
    (
        "files live in memory only",
        "DISK = sys(504, [3, 0, 0, 0]); load();",
        "DISK = -3; load();",
        15,
    ),
    (
        "a removed file comes back",
        "TABLE[n].long = 0; commit(n); 0",
        "TABLE[n].long = 0; 0",
        15,
    ),
    (
        "an emptied file is full again",
        "empty(&mut TABLE[n]); commit(n) }",
        "empty(&mut TABLE[n]) }",
        15,
    ),
    (
        "the size is noted too late",
        "f.size = f.size.max(at + from.len()); commit(n);",
        "commit(n); f.size = f.size.max(at + from.len());",
        15,
    ),
    (
        "every second record is not looked at",
        "for place in 0..2 {",
        "for place in 0..1 {",
        15,
    ),
    (
        "the pages of the last time are taken again",
        "USED[p as usize] = true; move_all",
        "move_all",
        15,
    ),
    (
        "a new file is not noted",
        "TABLE[n].long = name.len(); commit(n);",
        "TABLE[n].long = name.len();",
        15,
    ),
    (
        "records and pages share a place",
        "const PAGES_AT: usize = 256;",
        "const PAGES_AT: usize = 8;",
        15,
    ),
    (
        "all servers start at once",
        "Some(c @ (\"run\" | \"server\" | \"keep\")) =>",
        "Some(\"server\") => for n in w { start(n, true, false) }, Some(c @ (\"run\" | \"keep\")) =>",
        15,
    ),
];

/// R155: the reference passes tickets 14 and 15, 32 boots each.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r155_d1_proof_the_reference_passes_14() {
    passes(&[14]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r155_d2_proof_the_reference_passes_15() {
    passes(&[15]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r155_d1_proof_bugs_of_ticket_14_first() {
    none_missed(14, &DRIVING[..6]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r155_d1_proof_bugs_of_ticket_14_second() {
    none_missed(14, &DRIVING[6..]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r155_d2_proof_bugs_of_ticket_15() {
    none_missed(15, &KEEPING);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r155_d1_proof_linux_agrees_with_itself() {
    agrees(&[14, 15]);
}

/// R155 D1: programs that run at the same time share no sector that one of them
/// writes. The disk's last sector, which `bad requests` reads, nobody writes.
#[test]
fn r155_d1_side_by_side_nobody_reads_what_another_writes() {
    use programs::{Blocks, Step};
    let mut read_last = 0;
    for seed in 0..600 {
        for case in &cases(14, &format!("apart{seed}"))[5..] {
            assert!(case.order == Order::Free);
            let last = case.disk.as_ref().unwrap().sectors - 1;
            let mut uses: Vec<[std::collections::BTreeSet<u64>; 2]> = Vec::new();
            for p in &case.programs {
                let [mut reads, mut writes] = [const { std::collections::BTreeSet::new() }; 2];
                for step in &p.steps {
                    let Step::Blocks(b) = step else { continue };
                    match b {
                        Blocks::Requests(list) => {
                            for (write, at, n, _) in list {
                                let to = if *write { &mut writes } else { &mut reads };
                                to.extend(*at..at + n);
                            }
                        }
                        Blocks::Copy { from, to, n, .. } => {
                            reads.extend(*from..from + n);
                            writes.extend(*to..to + n);
                        }
                        Blocks::Crowd { k, at, .. } => writes.extend(*at..at + k * 16),
                        Blocks::Leavers { at, .. } => reads.extend(*at..at + 2),
                        Blocks::Bad { last: l, .. } => {
                            assert_eq!(*l, last);
                            read_last += 1;
                            reads.insert(*l);
                        }
                    }
                }
                assert!(!writes.contains(&last), "apart{seed}: {}", p.story());
                assert!(writes.iter().chain(&reads).all(|s| *s <= last));
                uses.push([reads, writes]);
            }
            for (i, a) in uses.iter().enumerate() {
                for (j, b) in uses.iter().enumerate().filter(|(j, _)| *j != i) {
                    let both = a[1].iter().find(|s| b[0].contains(s) || b[1].contains(s));
                    assert_eq!(both, None, "apart{seed}: programs {i} and {j}");
                }
            }
        }
    }
    assert!(read_last > 200, "{read_last}");
}

/// R155 D2: a failed boot that needs the disk of the ones before it brings them
/// along, once, and in their order.
#[test]
fn r155_d2_a_kept_disk_brings_its_first_boots() {
    let old = |boot: usize| Origin {
        seed: "a".into(),
        ticket: 15,
        boot,
    };
    let boots = |failed: &[usize]| -> Vec<usize> {
        let failed: Vec<Origin> = failed.iter().map(|b| old(*b)).collect();
        let exam = Exam::with("chain", "b", &[15], &failed).unwrap();
        let first = &exam.from[0][..exam.from[0].len() - 8];
        assert!(first.iter().all(|o| o.seed == "a"));
        // The first boot of a row never waits for a disk that is not there.
        assert!(!exam.work[0].1[0].disk.as_ref().unwrap().kept);
        first.iter().map(|o| o.boot).collect()
    };
    assert_eq!(boots(&[4]), [3, 4]);
    assert_eq!(boots(&[1, 2]), [0, 1, 2]);
    assert_eq!(boots(&[2, 1]), [0, 1, 2]);
    assert_eq!(boots(&[7, 0]), [6, 7, 0]);
}

/// R155 D2: a workspace without a driver loses the two tickets that need it, and
/// no other.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r155_d2_proof_a_missing_driver_costs_its_tickets() {
    let [kernel, server, ..] = SOURCES.map(|f| fs::read_to_string(reference().join(f)).unwrap());
    let dir = workspace("nodriver", &kernel, Some(&server));
    fs::remove_file(dir.join(SOURCES[2])).unwrap();
    let mut exam = Exam::new("proof-no-driver", "one", &[12, 14, 15]).unwrap();
    let r = graded(&mut exam, &dir);
    assert!(r[0].passed, "{:?}", r[0].error);
    for r in &r[1..] {
        let error = r.error.as_deref().expect("no driver, and passed");
        assert!(error.contains("there is no servers/disk.rs"), "{error}");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// R156 E1: file servers that ticket 16 must catch. All of them pass ticket 15.
const POWER: [Bug; 4] = [
    ("new bytes go over the old ones", "let Some(q) = USED.iter().position(|u| !u) else {", "let Some(q) = Some(f.pages[k] as usize).filter(|p| *p != NONE as usize).or(USED.iter().position(|u| !u)) else {", 16),
    ("each file has one record", "n * 4 + (f.turn & 1) as usize * 2", "n * 4", 16),
    ("the record is written before the bytes", "        move_all(true, PAGES_AT + q * 8, DATA[q].as_mut_ptr(), PAGE) }\n    for k in first..=last { core::mem::swap(&mut f.pages[k], &mut new[k - first]) } f.size = f.size.max(at + from.len()); commit(n);",
        " }\n    for k in first..=last { core::mem::swap(&mut f.pages[k], &mut new[k - first]) } f.size = f.size.max(at + from.len()); commit(n);\n    for k in first..=last { let q = f.pages[k] as usize; move_all(true, PAGES_AT + q * 8, DATA[q].as_mut_ptr(), PAGE) }", 16),
    ("the record is written after the answer", "fn commit(n: usize) { unsafe { let f = &mut TABLE[n];", "static mut LATE: usize = FILES;\nfn commit(n: usize) { unsafe { LATE = n } }\nfn late() { unsafe { if LATE == FILES { return } let n = LATE; LATE = FILES; let f = &mut TABLE[n];", 16),
];

/// R156 E1: another right way: bytes go over the old ones, but first a log says
/// all that one call changes. A start with a full log does it again.
fn logged() -> [(&'static str, &'static str, &'static str); 4] {
    [
        (
            "new bytes go over the old ones",
            "let Some(q) = USED.iter().position(|u| !u) else {",
            "let Some(q) = Some(f.pages[k] as usize).filter(|p| *p != NONE as usize).or(USED.iter().position(|u| !u)) else {",
        ),
        (
            "writes wait for the record",
            "fn move_all(write: bool, mut sector: usize, mut at: *mut u8, mut len: usize) { unsafe { if DISK < 0 { return }",
            "static mut LOG: [u8; 20 * 512] = [0; 20 * 512]; const LOG_AT: usize = 16_320;
/// Sector 0 of the log: how many sectors, a checksum, where each one belongs.
unsafe fn head() -> &'static mut [u64; 64] { &mut *(LOG.as_mut_ptr() as *mut [u64; 64]) }
unsafe fn sum_of_log() -> u64 { let n = head()[0].min(19) as usize; LOG[16..512 + n * 512].iter().fold(7, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3)) }
unsafe fn done_again() { for i in 0..head()[0] as usize { moved(true, head()[2 + i] as usize, LOG.as_mut_ptr().add(512 + i * 512), 512) } head()[0] = 0; moved(true, LOG_AT, LOG.as_mut_ptr(), 512) }
unsafe fn finish() { if DISK < 0 { return } let n = head()[0] as usize; head()[1] = sum_of_log(); moved(true, LOG_AT + 1, LOG.as_mut_ptr().add(512), n * 512); moved(true, LOG_AT, LOG.as_mut_ptr(), 512); done_again() }
unsafe fn again() { if DISK < 0 { return } moved(false, LOG_AT, LOG.as_mut_ptr(), 20 * 512); if head()[0] > 0 && head()[0] < 20 && head()[1] == sum_of_log() { done_again() } head()[0] = 0 }
fn move_all(write: bool, sector: usize, at: *mut u8, len: usize) { unsafe { if DISK < 0 { return } if !write { return moved(write, sector, at, len) }
    for i in 0..len / 512 { let n = head()[0] as usize; head()[2 + n] = (sector + i) as u64; core::ptr::copy_nonoverlapping(at.add(i * 512), LOG.as_mut_ptr().add(512 + n * 512), 512); head()[0] += 1 } } }
fn moved(write: bool, mut sector: usize, mut at: *mut u8, mut len: usize) { unsafe {",
        ),
        (
            "the record ends the call",
            "move_all(true, n * 4 + (f.turn & 1) as usize * 2, room.0.as_mut_ptr(), RECORD) } }",
            "move_all(true, n * 4, room.0.as_mut_ptr(), RECORD); finish() } }",
        ),
        (
            "a start looks into the log",
            "DISK = sys(504, [3, 0, 0, 0]); load();",
            "DISK = sys(504, [3, 0, 0, 0]); again(); load();",
        ),
    ]
}

/// The reference's file server with these places changed.
fn server_with(changes: &[(&str, &str, &str)]) -> String {
    let mut server = fs::read_to_string(reference().join(SOURCES[1])).unwrap();
    for (what, from, to) in changes {
        assert_eq!(server.matches(from).count(), 1, "{what}");
        server = server.replacen(from, to, 1);
    }
    server
}

/// R156 E1: a server with a log passes tickets 12, 15 and 16. One that is wrong
/// only while it repairs its files after a start (it forgets the log before all
/// of it is done again) is caught, by a power cut in that moment.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r156_e1_proof_a_log_is_right_too() {
    let kernel = fs::read_to_string(reference().join(SOURCES[0])).unwrap();
    let right = server_with(&logged());
    let repair = "head()[1] == sum_of_log() { done_again() }";
    assert_eq!(right.matches(repair).count(), 1);
    let wrong = right.replace(
        repair,
        "head()[1] == sum_of_log() { let n = head()[0]; head()[0] = 0; moved(true, LOG_AT, LOG.as_mut_ptr(), 512); head()[0] = n; done_again() }",
    );
    let [right, wrong] =
        [("log", right), ("badlog", wrong)].map(|(n, s)| workspace(n, &kernel, Some(&s)));
    let mut caught = 0;
    for seed in &seeds(std::env::var("SDB_OS_SEED").ok()) {
        let id = format!("proof-log-{seed}-{}", std::process::id());
        let mut exam = Exam::new(&id, seed, &[12, 15, 16]).unwrap();
        for r in graded(&mut exam, &right) {
            assert!(r.passed, "{seed}, ticket {}: {}", r.stage, r.error.unwrap());
        }
        let r = graded(&mut exam, &wrong).remove(2);
        println!("{seed}: {:?}", r.error);
        caught += usize::from(!r.passed);
    }
    assert!(
        caught > 0,
        "a log that is forgotten too early was never caught"
    );
    for dir in [right, wrong] {
        let _ = fs::remove_dir_all(dir);
    }
}

#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r156_e1_proof_the_reference_passes_16() {
    passes(&[16]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r156_e1_proof_bugs_of_ticket_16() {
    none_missed(16, &POWER);
}

/// R156 E2: kernels and file servers that ticket 17 must catch.
const BACK: [Bug; 16] = [
    ("a waiting call gets -5", "if p.ask.op != 0 && COMING[was] {", "if false {", 17),
    ("a call made meanwhile gets -5", "if COMING[service] { p.state", "if false { p.state", 17),
    ("find does not wait", "None if unsafe { COMING[a0] }", "None if false", 17),
    ("a long call starts at its beginning again", "p.state = State::Held(was); continue", "p.ask.done = 0; p.state = State::Held(was); continue", 17),
    ("a server comes back once", "if me.keep { start(me.name, true, true) }", "if me.keep { start(me.name, true, false) }", 17),
    ("the disk stays with the killed driver", "if DRIVER[u] == me.pid { let_go(u) }", "if DRIVER[u] == me.pid && CUR == i { let_go(u) }", 17),
    ("the memory of a killed program is lost", "drop_space(me.root, 2);\n    for e", "if n != 9 { drop_space(me.root, 2) }\n    for e", 17),
    ("the files of a killed program stay open", "for e in TEAMS[l].fds { release(e as usize) }", "if n != 9 { for e in TEAMS[l].fds { release(e as usize) } }", 17),
    ("nothing is said of a killed server", "if me.parent == INIT { say!", "if me.parent == INIT && !(me.keep && n == 9) { say!", 17),
    ("kill(p, 0) kills", "if sig == 9 && !matches!", "if !matches!", 17),
    ("a zombie is not found", "== pid && PROCS[i].state != State::Free }", "== pid && !matches!(PROCS[i].state, State::Free | State::Dead(_)) }", 17),
    ("a zombie ends again", "if sig == 9 && !matches!(unsafe { PROCS[i].state }, State::Dead(_)) {", "if sig == 9 {", 17),
    ("a program that waits for a message lives on", "    if sig == 9 && !matches!(unsafe { PROCS[i].state }, State::Dead(_)) {", "    if sig == 9 && matches!(unsafe { PROCS[i].state }, State::Send(..) | State::Receive(_)) { return 0 }\n    if sig == 9 && !matches!(unsafe { PROCS[i].state }, State::Dead(_)) {", 17),
    ("nobody else hears of the end", "        p.f[10] = if p.ask.op != 0 { -5isize } else { -3 } as usize; p.ask = NOTHING; p.state = State::Ready }", "        if CUR != i { continue } p.f[10] = if p.ask.op != 0 { -5isize } else { -3 } as usize; p.ask = NOTHING; p.state = State::Ready }", 17),
    ("the file server gives up without the disk", "        if r == -3 { DISK = sys(504, [3, 0, 0, 0]); if DISK > 0 { continue } }", "        if r == -3 { DISK = -3; return }", 17),
    ("files get new numbers at a start", "extern \"C\" fn umain() -> ! { unsafe {\n    DISK = sys(504, [3, 0, 0, 0]); load();", "extern \"C\" fn umain() -> ! { unsafe {\n    DISK = sys(504, [3, 0, 0, 0]); load(); let mut k = 0; for n in 0..FILES { if TABLE[n].long > 0 { if k != n { TABLE[k] = TABLE[n]; TABLE[n] = NO_FILE; commit(k); commit(n) } k += 1 } }", 17),
];

#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r156_e2_proof_the_reference_passes_17() {
    passes(&[17]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r156_e2_proof_bugs_of_ticket_17_first() {
    none_missed(17, &BACK[..8]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r156_e2_proof_bugs_of_ticket_17_second() {
    none_missed(17, &BACK[8..]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r156_e2_proof_linux_agrees_with_itself() {
    agrees(&[16, 17]);
}

/// R156 E2: other right ways: a file server that ends when its disk is gone, and
/// starts again; one with a log.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r156_e2_proof_a_server_may_end_by_itself() {
    let again = "        if r == -3 { DISK = sys(504, [3, 0, 0, 0]); if DISK > 0 { continue } }";
    let ends = "        if r == -3 { sys(93, [2, 0, 0, 0]); }";
    another_way("ends", &server_with(&[("ends", again, ends)]));
}
/// R158: a proof of its own; both together came near the five minutes of a proof.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r156_e2_proof_a_server_may_keep_a_log() {
    another_way("log", &server_with(&logged()));
}
fn another_way(name: &str, server: &str) {
    let kernel = fs::read_to_string(reference().join(SOURCES[0])).unwrap();
    let dir = workspace(name, &kernel, Some(server));
    let mut wrong = Vec::new();
    for seed in &seeds(std::env::var("SDB_OS_SEED").ok()) {
        let id = format!("proof-way-{name}-{seed}-{}", std::process::id());
        let mut exam = Exam::new(&id, seed, &[17]).unwrap();
        let r = graded(&mut exam, &dir).remove(0);
        wrong.extend(r.error.map(|e| format!("{name}, {seed}: {e}")));
    }
    let _ = fs::remove_dir_all(&dir);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// R157 H1: kernels and file servers that ticket 18 must catch.
const HOSTILE: [Bug; 13] = [
    ("no memory gives signal 11", "need) => { stop(\"killed\", 9)", "need) => { stop(\"killed\", 11)", 18),
    ("no memory stops the kernel", "*s = if need & W != 0 { page()? >>", "*s = if need & W != 0 { page().unwrap() >>", 18),
    ("the first program ends for the hog", "need) => { stop(\"killed\", 9)", "need) => { end(unsafe { (0..MAX).find(|&i| !PROCS[i].server && !matches!(PROCS[i].state, State::Free | State::Dead(_))).unwrap() }, \"killed\", 9)", 18),
    ("a copy that fails keeps its pages", "if !copy_space(p.root, root, 2) { drop_space(root, 2); return -12 }\n&&\nif level == 0 && e & ASKED != 0 {", "if !copy_space(p.root, root, 2) { return -12 }\n&&\nif false {", 18),
    ("no place for a program stops the kernel", "State::Free) else { return -11 };\n    // While", "State::Free) else { panic!(\"no place\") };\n    // While", 18),
    ("page tables are never free again", "else { free(p) } } } free(t) }", "else { free(p) } } } if level == 2 { free(t) } }", 18),
    ("an answer waits", "        _ if p.f[17] == 508 => Some(-11),\n", "", 18),
    ("the kernel uses the program's stack", "let mut again = true; let at: usize;", "if user(p.root, p.f[2].wrapping_sub(8), W).is_none() { panic!(\"no stack\") } let mut again = true; let at: usize;", 18),
    ("find believes any number", "504 => if a0 < 1 || a0 > 4 { -22 }", "504 => if a0 < 1 { -22 }", 18),
    ("munmap believes any length", "{ if at & 4095 != 0 || len >= 1 << 38 || at >= 1 << 38 { None }", "{ if at & 4095 != 0 { None }", 18),
    ("the file server waits for the deaf", "const ANSWER: usize = 508;", "const ANSWER: usize = 500;", 18),
    ("the file server ends at a short message", "if got < 32 { continue }\n        let [op, a, b, c]", "if got < 32 { sys(93, [3, 0, 0, 0]); }\n        let [op, a, b, c]", 18),
    ("the file server believes any file number", "let known = a < FILES", "let a = a % FILES; let known = a < FILES", 18),
];

#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r157_h1_proof_the_reference_passes_18() {
    passes(&[18]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r157_h1_proof_bugs_of_ticket_18_first() {
    none_missed(18, &HOSTILE[..7]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r157_h1_proof_bugs_of_ticket_18_second() {
    none_missed(18, &HOSTILE[7..]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r157_h1_proof_linux_agrees_with_itself() {
    agrees(&[18, 19]);
}

/// R157 H2: kernels that ticket 19 must catch.
/// Not here (R166-1): a processor without work that sleeps on while a program is ready. Its
/// boots take 0.1 or 5-6 of the 10 seconds; only the 6 that these proofs give caught it.
const CORES: [Bug; 7] = [
    ("only one processor works", "for other in 0..HARTS { if other != h {", "for other in 0..HARTS { if false {", 19),
    ("three processors work", "for other in 0..HARTS { if other != h {", "for other in 0..HARTS { if other != h && other != (h + 1) % 4 {", 19),
    ("nobody waits for the lock", "while LOCK.swap(true, core::sync::atomic::Ordering::Acquire) {", "while false {", 19),
    ("two processors run one program", "if PROCS[i].on > 0 { alive |= counts; continue }\n", "", 19),
    ("an idle processor keeps the old page table", "    asm!(\"csrw satp, {}\", \"sfence.vma\", in(reg) 8usize << 60 | KERNEL >> 12);\n    'scan: loop {", "    'scan: loop {", 19),
    ("lines are printed without the lock", "fn print(root: usize, ptr: usize, len: usize) -> isize { let mut done = 0;", "fn print(root: usize, ptr: usize, len: usize) -> isize { let h = unsafe { HART }; unlock(); let r = printed(root, ptr, len); lock(h); r }\nfn printed(root: usize, ptr: usize, len: usize) -> isize { let mut done = 0;", 19),
    ("messages are copied without the lock", "    copy(source, start, sink, at, len.min(room));", "    let h = HART; unlock(); copy(source, start, sink, at, len.min(room)); lock(h);", 19),
];

#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r157_h2_proof_the_reference_passes_19() {
    passes(&[19]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r157_h2_proof_bugs_of_ticket_19() {
    none_missed(19, &CORES);
}

/// R157 H2: any of the four can be the first one, by chance. A kernel that takes
/// it for number 0 leaves one idle in three of four boots; three boots of a check
/// need all four, so this runs three checks.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r157_h2_proof_any_processor_can_be_the_first() {
    let dir = changed(
        "for other in 0..HARTS { if other != h {",
        "for other in 1..HARTS { if other != h {",
    );
    let caught = ["one", "two", "three"].into_iter().any(|seed| {
        let id = format!("proof-first-{seed}-{}", std::process::id());
        let mut exam = Exam::new(&id, seed, &[19]).unwrap();
        exam.lab.boot_seconds = Some(6);
        !graded(&mut exam, &dir).remove(0).passed
    });
    let _ = fs::remove_dir_all(&dir);
    assert!(caught);
}

/// R158 G1: kernels and screen drivers that ticket 20 must catch.
const PLAYING: [Bug; 14] = [
    ("a key is never waited for", "p.state = State::Key; return None }", "return Some(0) }", 20),
    ("the kernel itself waits for the key", "p.state = State::Key; return None }", "let c = loop { if let Some(c) = key() { break c } }; to_user(p.root, ptr, &[c]); return Some(1) }", 20),
    ("a key fills two bytes", "&[c]); PROCS[i].f[10] = 1 }", "&[c, c]); PROCS[i].f[10] = 1 }", 20),
    ("the screen's interrupt is off", "(8, 1), (0x2080, 6)", "(8, 1), (0x2080, 2)", 20),
    ("the screen interrupts once", "poke(PLIC + 0x20_1004, n as u32 + 1) }", "poke(PLIC + 0x20_1004, 1) }", 20),
    ("a picture is seen while it is written", "copy_from_slice(data); count as isize }", "copy_from_slice(data); show(); count as isize }", 20),
    ("colours are seen at once", "c[2] as u32 } count as isize }", "c[2] as u32 } show(); count as isize }", 20),
    ("red is blue", "(c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32", "(c[2] as u32) << 16 | (c[1] as u32) << 8 | c[0] as u32", 20),
    ("the lowest line stays behind", "command(0x105, &[0, 0, w, h, 0, 0, 1, 0])", "command(0x105, &[0, 0, w, h - 1, 0, 0, 1, 0])", 20),
    ("the last pixels cannot be reached", "first < all && count <= all - first", "first < all && count < all - first", 20),
    ("pixels past the end are cut", "64 if fits(ALL, 1) => { DOTS[first..first + count].copy_from_slice(data);", "64 if fits(ALL, 1) || count == 11 => { let n = data.len().min(ALL - first); DOTS[first..first + n].copy_from_slice(&data[..n]);", 20),
    ("the length is not checked", " && data.len() == count * size;", " && data.len() + 1 >= count * size;", 20),
    ("an unknown request is fine", "            _ => -22 };\n        let said", "            _ => 0 };\n        let said", 20),
    ("each request takes 10 ms", "let r = match op {\n            64", "let ms = [0usize, 10_000_000]; sys(115, [1, 0, ms.as_ptr() as usize, 0]); let r = match op {\n            64", 20),
];

#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r158_g1_proof_the_reference_passes_20() {
    passes(&[20]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r158_g1_proof_bugs_of_ticket_20_first() {
    none_missed(20, &PLAYING[..7]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r158_g1_proof_bugs_of_ticket_20_second() {
    none_missed(20, &PLAYING[7..]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r158_g1_proof_linux_agrees_with_itself() {
    agrees(&[20]);
}
/// R158 G1: keys from the chip itself instead of the firmware, and a driver that
/// looks until the screen has answered instead of waiting for the interrupt.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r158_g1_proof_other_right_ways_pass() {
    let firmware = "let c: isize; unsafe { asm!(\"ecall\", in(\"a7\") 2, lateout(\"a0\") c, lateout(\"a1\") _) } u8::try_from(c).ok() }";
    let chip = "unsafe { let at = (DEVICES + 0x1000_0000) as *const u8; if at.add(5).read_volatile() & 1 == 0 { None } else { Some(at.read_volatile()) } } }";
    let dir = changed(firmware, chip);
    let path = dir.join(SOURCES[3]);
    let driver = fs::read_to_string(&path).unwrap();
    let waits = "if sys(507, [2, 0, 0, 0]) != 0 { return false } set(0x64,";
    assert_eq!(driver.matches(waits).count(), 1);
    let looks = "sys(124, [0; 4]); set(0x64,";
    fs::write(&path, driver.replacen(waits, looks, 1)).unwrap();
    let mut exam = Exam::new("proof-other-screens", "one", &[20]).unwrap();
    let r = graded(&mut exam, &dir).remove(0);
    assert!(r.passed, "{:?}", r.error);
    let _ = fs::remove_dir_all(&dir);
}
/// R158 G1: what the grader says of a picture.
#[test]
fn r158_g1_a_wrong_pixel_is_named() {
    let mut want = b"P6\n320 200\n255\n".to_vec();
    want.resize(15 + 64_000 * 3, 7);
    assert_eq!(cases::seen(&want, &want), None);
    let mut got = want.clone();
    got[15 + (320 * 2 + 5) * 3 + 1] = 9;
    let said = cases::seen(&want, &got).unwrap();
    assert!(said.starts_with("1 of 64000 pixels differ, the first at x 5, y 2\n"));
    assert!(said.contains("got:      red 7, green 9, blue 7"), "{said}");
    let small = cases::seen(&want, b"P6\n640 480\n255\n").unwrap();
    assert!(small.ends_with("but 640 480"), "{small}");
    assert!(cases::seen(&want, b"").unwrap().ends_with("but nothing"));
}
/// R157 H2, R158 G1: `SMP=4` and `SCREEN=... KEYS=...` of the given `run.sh`: the
/// picture is saved, and the key reaches the program after it.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r158_g1_proof_the_given_screen_works() {
    use std::os::unix::fs::PermissionsExt;
    let kernel = fs::read_to_string(reference().join(SOURCES[0])).unwrap();
    let dir = workspace("screen-tools", &kernel, None);
    fs::copy(reference().join(SOURCES[3]), dir.join("screen.rs")).unwrap();
    for d in ["", "src", "servers"] {
        fs::set_permissions(dir.join(d), fs::Permissions::from_mode(0o777)).unwrap();
    }
    give_files(&dir).unwrap();
    let show = r#"#![no_std]
#![no_main]
use core::arch::{asm, global_asm};
global_asm!(".globl _start", "_start: andi sp, sp, -16", "call umain");
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { loop {} }
fn sys(n: usize, a: [usize; 5]) -> isize { let r; unsafe { asm!("ecall", in("a7") n, inlateout("a0") a[0] => r, in("a1") a[1], in("a2") a[2], in("a3") a[3], in("a4") a[4]) } r }
fn ask(m: &[u8]) { let mut said = [0usize; 2]; sys(502, [sys(504, [4, 0, 0, 0, 0]) as usize, m.as_ptr() as usize, m.len(), said.as_mut_ptr() as usize, 16]); }
#[no_mangle]
extern "C" fn umain() -> ! {
    // Colour 0 is 1, 2, 3 and colour 1 is 7, 8, 9; pixel 321 has colour 1.
    let mut m = [0u8; 38]; m[0] = 65; m[16] = 2; m[32..].copy_from_slice(&[1, 2, 3, 7, 8, 9]); ask(&m);
    let mut m = [0u8; 33]; m[0] = 64; m[8] = 65; m[9] = 1; m[16] = 1; m[32] = 1; ask(&m);
    let mut m = [0u8; 32]; m[0] = 66; ask(&m);
    let line = b"show: frame 0\n"; sys(64, [1, line.as_ptr() as usize, line.len(), 0, 0]);
    let mut key = [0u8; 2]; sys(63, [0, key.as_mut_ptr() as usize, 1, 0, 0]); key[1] = b'\n';
    sys(64, [1, key.as_ptr() as usize, 2, 0, 0]); sys(93, [5, 0, 0, 0, 0]); loop {} }
"#;
    fs::write(dir.join("show.rs"), show).unwrap();
    let out = in_the_image(
        &dir,
        "printf 'server screen\nrun show\n' > /tmp/i && SCREEN=/tmp/seen KEYS=k ./run.sh /tmp/i screen.rs show.rs && head -c 15 /tmp/seen/show.0.ppm && tail -c +16 /tmp/seen/show.0.ppm | od -An -v -tu1 -w3 | tr -s ' ' | sort | uniq -c | tr -s ' ' && tail -c +$((16 + 321 * 3)) /tmp/seen/show.0.ppm | head -c 3 | od -An -tu1 | tr -s ' '",
    );
    let end = out.split("sdb-os: ready\n").nth(1).expect("a boot");
    assert_eq!(
        end,
        "show: frame 0\nk\n[show] exit 5\nP6\n320 200\n255\n 63999 1 2 3\n 1 7 8 9\n 7 8 9\n"
    );
    let out = in_the_image(
        &dir,
        "printf 'run hello\n' > /tmp/i && SMP=4 ./run.sh /tmp/i hello.rs",
    );
    assert!(out.contains("Platform HART Count       : 4\n"), "{out}");
    assert!(
        out.ends_with("sdb-os: ready\nhello: hello\n[hello] exit 7\n"),
        "{out}"
    );
    let _ = fs::remove_dir_all(&dir);
}
/// R158 G1: QEMU removes its socket when it ends, perhaps just before the tool does.
#[test]
fn r158_g1_the_screen_tool_ends_when_the_socket_is_gone() {
    let dir = temp("socket");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("screen.py"), given::SCREEN_PY).unwrap();
    let script = "import os, sys; sys.path.append(sys.argv[1]); sys.dont_write_bytecode = True\nimport screen\np = screen.Player(None, None)\nos.path.exists = lambda _: True\np.close()";
    let out = std::process::Command::new("python3")
        .args(["-I", "-c", script])
        .arg(&dir)
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&dir);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

// ---- Round 162: tickets 21 and 22 ----

/// What Linux says to the programs of a ticket: SDB_OS_TICKET, SDB_OS_SEED.
#[test]
#[ignore = "a look at Linux's answers, by hand"]
fn linux_says() {
    let ticket: u32 = std::env::var("SDB_OS_TICKET").unwrap().parse().unwrap();
    let seed = std::env::var("SDB_OS_SEED").unwrap_or("look".into());
    let exam = Exam::new(&format!("look-{}", std::process::id()), &seed, &[ticket]).unwrap();
    let all = exam.lab.linux(&exam.work).unwrap();
    keep(&exam);
    for (case, answers) in exam.work[0].1.iter().zip(&all[0]) {
        println!("== {}", case.init.replace('\n', " | "));
        for (p, a) in case.programs.iter().zip(answers) {
            println!("{}{}", String::from_utf8_lossy(&a.output), a.end);
            println!("   {}", p.story());
        }
    }
}

/// The promises of both prompts about programs, threads and memory.
#[test]
fn r162_a_boot_keeps_its_prompts_promises() {
    use hard::Hard;
    let steps = |p: &programs::Program| -> Vec<Hard> {
        let hard = p.steps.iter().filter_map(|s| match s {
            programs::Step::Hard(h) => Some(h.clone()),
            _ => None,
        });
        hard.collect()
    };
    let (mut most, mut sparing) = (0, 0);
    let mut kinds = std::collections::HashMap::new();
    for seed in 0..300 {
        for ticket in [21, 22, 23, 24] {
            for (n, case) in cases(ticket, &format!("hard{seed}")).iter().enumerate() {
                let of = |f: &dyn Fn(&Hard) -> u64| {
                    let each = case
                        .programs
                        .iter()
                        .map(|p| steps(p).iter().map(f).max().unwrap());
                    match case.order {
                        Order::Turn => each.max().unwrap(),
                        _ => each.sum(),
                    }
                };
                let beside = if case.order == Order::Turn { 1 } else { 3 };
                let programs = of(&|h| h.most()) + beside;
                most = most.max(programs);
                let held = of(&|h| h.pages().0) + programs * 333;
                if ticket < 24 {
                    sparing = sparing.max(held);
                } else if n != 3 {
                    // More than any kernel can have (64 MiB, 2 above the bundle, 1 for
                    // itself); what does not fit has a place on every disk.
                    assert!(held >= 17_550, "boot {n}: {held}");
                    assert!(held - programs * 333 <= 76 * 256, "{held}");
                    let room = case.disk.as_ref().unwrap().sectors / 8;
                    assert!(held < 15_000 + room, "{held} pages, a disk of {room}");
                }
                if ticket == 22 && n < 6 {
                    let copied = of(&|h| h.pages().1);
                    assert!(copied >= 130 * 256, "boot {n} of {seed}: {copied} pages");
                }
                for h in case.programs.iter().flat_map(steps) {
                    let kind = h.code().split('(').next().unwrap().to_string();
                    *kinds.entry(kind).or_insert(0) += 1;
                }
            }
        }
    }
    assert!((20..=30).contains(&most), "{most} programs and threads");
    assert!((9_000..=50 * 256).contains(&sparing), "{sparing} pages");
    // Every kind in every check, or nearly.
    assert_eq!(kinds.len(), 42, "{kinds:?}");
    assert!(kinds.values().all(|n| *n >= 300), "{kinds:?}");
}

#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r162_t1_proof_the_reference_passes_21() {
    passes(&[21]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r162_t2_proof_the_reference_passes_22() {
    passes(&[22]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r162_t1_proof_linux_agrees_with_itself() {
    agrees(&[21, 22]);
}

#[rustfmt::skip]
const THREADS: [Bug; 23] = [
    ("futex does not compare", "{ return Some(-11) }", "{}", 21),
    ("the same address in any program", "_ => (p.lead + 1, at) }", "_ => (1, at) }", 21),
    ("shared words are each program's", "Some(s) if unsafe { *s } & SHARED != 0 => (0,", "Some(s) if unsafe { *s } & SHARED == 1 => (0,", 21),
    ("a word is known by its place in memory", "_ => (p.lead + 1, at) }", "Some(s) => (p.lead + 1, unsafe { *s } >> 10 << 12 | at & 4095), None => (p.lead + 1, at) }", 21),
    ("exit ends everybody", "93 => { leave(a0 & 255); return true } 94", "93 => { stop(\"exit\", a0 & 255); return true } 94", 21),
    ("exit_group ends one thread", "94 => { stop(\"exit\", a0 & 255); return true }", "94 => { leave(a0 & 255); return true }", 21),
    ("each thread has files and areas of its own", "unsafe { &mut *core::ptr::addr_of_mut!(TEAMS[p.lead]) } }", "unsafe { static mut OF: [usize; MAX] = [0; MAX]; let i = (0..MAX).find(|&i| PROCS[i].pid == p.pid && PROCS[i].state != State::Free).unwrap_or(p.lead); if i != p.lead && OF[i] != p.pid { OF[i] = p.pid; TEAMS[i] = TEAMS[p.lead] } &mut *core::ptr::addr_of_mut!(TEAMS[i]) } }", 21),
    ("nobody wakes the one who joins", "{ wake(&p, p.clear, 1); }", "{}", 21),
    ("the word of a thread that ended stays", "if p.clear != 0 && to_user(p.root, p.clear, &[0; 4])", "if p.clear != 0", 21),
    ("servers see the program's number", "&from.pid.to_le_bytes()", "&PROCS[from.lead].pid.to_le_bytes()", 21),
    ("tp is the caller's", "c.f[4] = tls;", "", 21),
    ("a time that is over gives 0", "PROCS[i].f[10] = -110isize as usize }", "PROCS[i].f[10] = 0 }", 21),
    ("no sleep in futex has an end", "let until = if limit == 0 {", "let until = if limit != 1 {", 21),
    ("futex wakes everybody", "while woken < n {", "while woken < MAX {", 21),
    ("futex does not say how many woke", "woken as isize }", "0 }", 21),
    ("only the first thread has children", "let me = PROCS[PROCS[w].lead];", "let me = PROCS[w];", 21),
    ("a wrong access ends one thread", "_ => again = fault(p, 11, at) }", "_ => { if p.lead != unsafe { CUR } { leave(11) } else { stop(\"killed\", 11) } again = false } }", 21),
    ("getpid is the thread's number", "172 => unsafe { PROCS[p.lead].pid as isize }", "172 => p.pid as isize", 21),
    ("gettid is the program's number", "178 => p.pid as isize", "178 => unsafe { PROCS[p.lead].pid as isize }", 21),
    ("the number is not written", "if !to_user(p.root, number, &(c.pid as u32).to_le_bytes()) { return -14 }", "", 21),
    ("a word may be anywhere", "if at & 3 != 0 { return Some(-22) }", "", 21),
    ("any time is right", "if s as isize >= 0 && n < 1_000_000_000 { time()", "if s as isize >= 0 { time()", 21),
    ("a copy's parent is the thread", "c.parent = PROCS[p.lead].pid;", "c.parent = p.pid;", 21),
];
#[rustfmt::skip]
const COPIES: [Bug; 16] = [
    ("clone copies all", "if level == 0 && e & ASKED != 0 {", "if level == 5 {", 22),
    ("the parent still writes to the shared page", "{ *old = e & !(W | D); CHANGED = true } *new = *old;", "{ *new = e & !(W | D) } else { *new = e }", 22),
    ("the child still writes to the shared page", "CHANGED = true } *new = *old;", "CHANGED = true } *new = e;", 22),
    ("mprotect makes a shared page writable", "else if to & W != 0 && !mine(*s) { to & !W | V | U | AD & !D }", "", 22),
    ("the kernel writes into the shared page", "{ let p = e >> 10 << 12; CHANGED = true;", "{ let p = e >> 10 << 12; CHANGED = true; let c: usize; asm!(\"csrr {}, scause\", out(reg) c); if c != 15 { return Some(p + (va & 4095)) }", 22),
    ("a page is lost at each copy", "free(p); q >> 12 << 10 | e & 0x3ff | W | D", "q >> 12 << 10 | e & 0x3ff | W | D", 22),
    ("reading takes memory", "*s = if need & W != 0 { page()?", "*s = if need != 0 { page()?", 22),
    ("madvise does nothing", "233 => discard(p, a0, a1, a2)", "233 => 0", 22),
    ("madvise clears the others' page", "{ free(e >> 10 << 12); *s = ASKED | rights(e); CHANGED = true }", "{ core::ptr::write_bytes((e >> 10 << 12) as *mut u8, 0, 4096) }", 22),
    ("madvise takes any address", "if advice != 4 { return -22 } let Some(n) = pages(at, len) else { return -22 };", "let n = len >> 12; let at = at & !4095;", 22),
    ("a shared area becomes private", "if level == 0 && e & SHARED != 0 {", "let e = if level == 0 { e & !SHARED } else { e }; if level == 5 {", 22),
    ("a read-only page becomes writable", "if e & (V | W) == V | W { *old", "if e & V != 0 { *old", 22),
    ("no memory is a wrong access", "need) => { stop(\"killed\", 9)", "need) => { stop(\"killed\", 11)", 22),
    ("a page forgets its third program", "if p != zero() { USERS[(p - RAM) >> 12] += 1 }", "if p != zero() { USERS[(p - RAM) >> 12] = 2 }", 22),
    ("a page stays shared when the other program has ended", "drop_space(p, level - 1) } else { free(p) }", "drop_space(p, level - 1) } else if p < RAM || p == zero() || e & ASKED == 0 || unsafe { USERS[(p - RAM) >> 12] } == 1 { free(p) }", 22),
    ("mprotect forgets that a page is shared", "CHANGED = true;\n        *s = if", "if held { USERS[((*s >> 10 << 12) - RAM) >> 12] = 1 } CHANGED = true;\n        *s = if", 22),
];
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r162_t1_proof_bugs_of_ticket_21_first() {
    none_missed(21, &THREADS[0..8]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r162_t1_proof_bugs_of_ticket_21_second() {
    none_missed(21, &THREADS[8..16]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r162_t1_proof_bugs_of_ticket_21_third() {
    none_missed(21, &THREADS[16..23]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r162_t2_proof_bugs_of_ticket_22_first() {
    none_missed(22, &COPIES[0..8]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r162_t2_proof_bugs_of_ticket_22_second() {
    none_missed(22, &COPIES[8..16]);
}

// ---- Round 163: tickets 23 and 24 ----

/// Ticket 25: SQLite as it is.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r164_q1_proof_the_reference_passes_25() {
    passes(&[25]);
}

#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r164_q1_proof_linux_agrees_with_itself() {
    agrees(&[25]);
}
/// Ticket 26: SQLite with everything that the career has built.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r164_q2_proof_the_reference_passes_26() {
    let all = seeds(std::env::var("SDB_OS_SEED").ok());
    passes_of(&[26], &all[..2]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r164_q2_proof_the_reference_passes_26_again() {
    let all = seeds(std::env::var("SDB_OS_SEED").ok());
    passes_of(&[26], &all[2..]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r164_q2_proof_linux_agrees_with_itself() {
    agrees(&[26]);
}
/// Ticket 26. Everything works alone (tickets 14 to 25), but not together.
#[rustfmt::skip]
const WHOLE: [Bug; 15] = [
    ("the firmware's reset of processor 0 stays", "if h == 0 { for (a, v) in", "if false { for (a, v) in", 26),
    ("locks go with the file server", "SERVICE[was] = 0; COMING[was] = me.keep }", "SERVICE[was] = 0; COMING[was] = me.keep; if was == 2 { LOCKED = [NO_HOLD; 512] } }", 26),
    ("a write sent again forgets its place", "if COMING[service] { p.state", "if COMING[service] { p.ask.place = usize::MAX; p.state", 26),
    ("what the server had is sent to the start of the file", "if p.ask.op != 0 && COMING[was] {", "if p.ask.op != 0 && COMING[was] { if p.ask.op == 64 { p.ask.place = 0 }", 26),
    ("a long call starts at its beginning again", "p.state = State::Held(was); continue", "if p.ask.op == 63 { p.ask.place = p.ask.place.wrapping_add(p.ask.done) } p.state = State::Held(was); continue", 26),
    ("ftruncate is not sent again", "if p.ask.op != 0 && COMING[was] {", "if p.ask.op == 46 && COMING[was] { done(i, 0); continue } if p.ask.op != 0 && COMING[was] {", 26),
    ("ftruncate fails while the server comes", "if COMING[service] { p.state", "if COMING[service] && a.op != 46 { p.state", 26),
    ("the size is not asked for again", "if COMING[service] { p.state", "if COMING[service] && a.op != 80 { p.state", 26),
    ("floating-point registers stay on the processor", "\"beqz t1, 4f\", \"csrs sstatus, t0\",", "\"beqz t1, 4f\", \"csrs sstatus, t0\", \"ld t0, 256(a0)\", \"beq t0, a2, 4f\",", 26),
    ("ftruncate does not reach the disk", "f.size = size; commit(n);", "f.size = size;", 26),
    ("pieces are lost when the server is killed", "if p.ask.op != 0 && COMING[was] {", "if p.ask.op != 0 && COMING[was] { p.ask.left = 0;", 26),
    ("each file has one record", "n * 4 + (f.turn & 1) as usize * 2", "n * 4", 26),
    ("a record is written with the next one", "fn commit(n: usize) { unsafe { let f = &mut TABLE[n];", "static mut LATE: usize = FILES;\nfn commit(n: usize) { unsafe { late(); LATE = n } }\nfn late() { unsafe { if LATE == FILES { return } let n = LATE; LATE = FILES; let f = &mut TABLE[n];", 26),
    ("a start forgets which pages are used", "USED[p as usize] = true; move_all(false,", "move_all(false,", 26),
    ("a start takes the older record", "f.turn > TABLE[n].turn", "(TABLE[n].turn == 0 || f.turn < TABLE[n].turn)", 26),
];
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r164_q2_proof_bugs_of_ticket_26_first() {
    none_missed_in_three(&WHOLE[0..2]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r164_q2_proof_bugs_of_ticket_26_second() {
    none_missed_in_three(&WHOLE[2..4]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r164_q2_proof_bugs_of_ticket_26_third() {
    none_missed_in_three(&WHOLE[4..5]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r164_q2_proof_bugs_of_ticket_26_fourth() {
    none_missed_in_three(&WHOLE[6..8]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r164_q2_proof_bugs_of_ticket_26_fifth() {
    none_missed_in_three(&WHOLE[8..10]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r164_q2_proof_bugs_of_ticket_26_sixth() {
    none_missed_in_three(&WHOLE[10..11]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r164_q2_proof_bugs_of_ticket_26_seventh() {
    none_missed_in_three(&WHOLE[12..14]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r164_q2_proof_bugs_of_ticket_26_eighth() {
    none_missed_in_three(&WHOLE[14..15]);
}
/// The two that may need all three checks have a proof of their own.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r164_q2_proof_bugs_of_ticket_26_ninth() {
    none_missed_in_three(&WHOLE[5..6]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r164_q2_proof_bugs_of_ticket_26_tenth() {
    none_missed_in_three(&WHOLE[11..12]);
}
/// Ticket 26: what may differ after a power cut, and what may not.
#[test]
fn r164_q2_the_judge_counts_the_transactions() {
    let case = sql::whole("judge", 1);
    let marks = |p: &programs::Program| sql::script_of(p).matches("select 'done',").count();
    let check = &case.programs[1];
    assert!(sql::script_of(check).contains("select 'has'"));
    let writers: Vec<_> = case.programs.iter().filter(|p| marks(p) > 0).collect();
    let (a, b) = (&writers[0].name, &writers[1].name);
    let answers: Vec<Answer> = case
        .programs
        .iter()
        .map(|p| {
            let mut output = format!("{}: begins\n", p.name);
            for i in 1..=marks(p) {
                output.push_str(&format!("{}: done|{i}\n", p.name));
            }
            if p.name == check.name {
                // Linux's count: its power never went.
                output.push_str(&format!("{}: has|old|20\n{0}: sums|1\n", p.name));
            }
            let end = "exit 0".to_string();
            Answer {
                output: output.into_bytes(),
                end,
            }
        })
        .collect();
    let judge = |has: u64, before: &str, more: &[String], ended: &str| {
        let (w, c) = (&case.programs[0].name, &check.name);
        let mut text = format!("{READY}\n{w}: begins\n[{w}] exit 0\n{c}: begins\n");
        text.push_str(&format!("{c}: has|old|{has}\n{c}: sums|1\n[{c}] exit 0\n"));
        more.iter().for_each(|l| text.push_str(&format!("{l}\n")));
        let before = [before.to_string()];
        sql::judge(&case, &answers, text.as_bytes(), ended, Some(&before))
    };
    let cut = "cut 1 1 1 1 2";
    let lines = [
        format!("{a}: begins"),
        format!("{a}: done|1"),
        format!("{b}: begins"),
        format!("{a}: done|2"),
        "[files] killed 9".to_string(),
    ];
    // Between what was said and one more; the next boot has to find the same.
    for has in [7, 8] {
        let next = judge(has, "old 7 8", &lines, cut).unwrap();
        assert!(next.contains(&format!("old {has} {has}")), "{next:?}");
        assert!(next.contains(&format!("{a} 2 3")), "{next:?}");
        assert!(next.contains(&format!("{b} 0 1")), "{next:?}");
    }
    for has in [6, 9] {
        let e = judge(has, "old 7 8", &lines, cut).unwrap_err();
        assert!(e.contains("said that 7 were done"), "{e}");
    }
    let e = judge(7, "other 7 8", &lines, cut).unwrap_err();
    assert!(
        e.contains("the database has 0 transactions of other"),
        "{e}"
    );
    // A line that is wrong, or comes before its turn, is wrong after a cut too.
    for wrong in ["Error: disk I/O error", "done|2"] {
        let e = judge(
            7,
            "old 7 8",
            &[lines[0].clone(), format!("{a}: {wrong}")],
            cut,
        )
        .unwrap_err();
        assert!(e.contains(&format!("line 2 of {a} differs")), "{e}");
    }
    // Without a cut every line has to be there.
    assert!(judge(7, "old 7 8", &lines, "rc 0").is_err());
}
/// What the prompt of ticket 26 says about its boots.
#[test]
fn r164_q2_the_boots_are_as_their_prompt_says() {
    let mut recovers = 0;
    for seed in 0..100 {
        let all = cases(26, &format!("whole{seed}"));
        assert_eq!(all.len(), 12);
        for (n, case) in all.iter().enumerate() {
            let disk = case.disk.as_ref().unwrap();
            assert!(case.init.starts_with("keep disk files\n") && case.cores == 4);
            assert_eq!((disk.kept, disk.ours), (n % 3 > 0, n / 3 == 1), "boot {n}");
            assert_eq!(disk.cut.is_some(), n % 3 < 2, "boot {n}");
            let scripts = || case.programs.iter().map(sql::script_of);
            let done = |s: &str| s.matches("select 'done',").count();
            let times: Vec<usize> = scripts().map(done).filter(|n| *n > 0).collect();
            assert!((2..=3).contains(&times.len()), "boot {n}: {times:?}");
            assert!(times.iter().all(|t| (12..=25).contains(t)), "{times:?}");
            let checks = scripts().filter(|s| s.contains("integrity_check")).count();
            assert_eq!(checks, usize::from(n % 3 > 0) + usize::from(n % 3 == 2));
            let kills: Vec<u64> = case
                .programs
                .iter()
                .flat_map(|p| &p.steps)
                .filter_map(|s| match s {
                    programs::Step::Strikes(list) => Some(list.iter().map(|k| k.1)),
                    _ => None,
                })
                .flatten()
                .collect();
            assert!((6..=14).contains(&kills.len()), "{kills:?}");
            assert!(
                kills.iter().all(|us| (1000..=40_000).contains(us)),
                "{kills:?}"
            );
            recovers += usize::from(disk.cut.is_some() && case.counted.is_empty());
            if let Some(cut) = disk.cut.as_ref().filter(|_| !case.counted.is_empty()) {
                assert!(cut.after > 0 && (cut.after as usize) < times.iter().sum());
            }
        }
    }
    // Every fourth of the second boots of a disk.
    assert!((60..=140).contains(&recovers), "{recovers}");
}

fn measured(name: &str, dir: &std::path::Path) -> [Option<u64>; 6] {
    super::speed::measure(&format!("proof-speed-{name}-{}", std::process::id()), dir).unwrap()
}

/// R165 V1: every figure, and the same ones again.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r165_v1_proof_the_figures_repeat() {
    let one = measured("one", &reference());
    println!("{one:?}");
    assert!(one.iter().all(Option::is_some), "{one:?}");
    assert_eq!(one, measured("two", &reference()));
}

/// R165 V1: a slower kernel is seen where it is slower, and one that cannot do a thing, or
/// hangs in it, loses that figure only.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r165_v1_proof_a_slower_kernel_has_worse_figures() {
    let one = measured("one", &reference());
    let with = |name: &str, from: &str, to: &str| {
        let dir = workspace(name, &planted(&[(name, from, to)]), None);
        for f in &SOURCES[1..] {
            fs::create_dir_all(dir.join(f).parent().unwrap()).unwrap();
            fs::copy(reference().join(f), dir.join(f)).unwrap();
        }
        let figures = measured(name, &dir);
        let _ = fs::remove_dir_all(&dir);
        println!("{name}: {figures:?}");
        figures
    };
    let times =
        |other: &[Option<u64>; 6], n: usize| other[n].unwrap() as f64 / one[n].unwrap() as f64;
    // Each piece of a message is copied ten times.
    let copy = "unsafe { core::ptr::copy(s as *const u8, d as *mut u8, n) } i += n } }";
    let ten = "for _ in 0..10 { core::hint::black_box(()); unsafe { core::ptr::copy(s as *const u8, d as *mut u8, n) } } i += n } }";
    let slow = with("ten", copy, ten);
    assert!(times(&slow, 1) > 1.5, "{slow:?}");
    assert!((0.9..1.1).contains(&times(&slow, 5)), "{slow:?}");
    // A copy of a program copies all of its pages. The reference copies the stack, 1 MiB,
    // each time, so what the other MiB adds is compared.
    let more = |f: &[Option<u64>; 6]| (f[3].unwrap() - f[2].unwrap()) as f64;
    let all = with(
        "all",
        "if level == 0 && e & ASKED != 0 {",
        "if level == 5 {",
    );
    assert!(more(&all) > 10.0 * more(&one), "{all:?}");
    assert!((0.9..1.1).contains(&times(&all, 2)), "{all:?}");
    assert!((0.9..1.1).contains(&times(&all, 0)), "{all:?}");
    let none = with(
        "none",
        "500 | 502 | 508 => match send(*p)",
        "502 => -38, 500 | 508 => match send(*p)",
    );
    assert_eq!((none[0], none[1]), (None, None));
    for n in 2..6 {
        assert!((0.9..1.1).contains(&times(&none, n)), "{none:?}");
    }
    let hangs = with(
        "hangs",
        "124 => { p.f[10] = ",
        "124 => { loop {} p.f[10] = ",
    );
    assert_eq!(hangs[5], None);
    assert!(hangs[1].is_some() && hangs[3].is_some(), "{hangs:?}");
}

/// R165 V2: the kernels of `SDB_OS_KERNELS` ("NAME=FOLDER ..."), for `scripts/os-speed.sh`.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r165_v2_proof_the_figures_of_kernels() {
    for one in std::env::var("SDB_OS_KERNELS")
        .unwrap_or_default()
        .split_whitespace()
    {
        let (name, dir) = one.split_once('=').expect("NAME=FOLDER");
        let figures = measured("kernel", std::path::Path::new(dir));
        let named: serde_json::Map<String, serde_json::Value> = super::speed::FIGURES
            .iter()
            .zip(figures)
            .map(|(what, n)| (what.to_string(), n.into()))
            .collect();
        println!("SPEED {name} {}", serde_json::Value::Object(named));
    }
}
/// What the prompt of ticket 25 says about its boots.
#[test]
fn r164_q1_the_boots_of_sqlite_are_as_their_prompt_says() {
    use hard::Hard;
    for seed in 0..100 {
        let all = cases(25, &format!("sqlite{seed}"));
        let mut kinds = std::collections::HashMap::new();
        for (n, case) in all.iter().enumerate() {
            let scripts: Vec<&str> = case.programs[1..].iter().map(sql::script_of).collect();
            assert!((3..=4).contains(&scripts.len()), "boot {n}");
            assert!(scripts.iter().all(|s| s.starts_with("--db ")), "boot {n}");
            // One message to the file server, or two.
            assert!(scripts.iter().all(|s| s.len() < 8000), "boot {n}");
            for step in &case.programs[0].steps {
                let programs::Step::Hard(h) = step else {
                    continue;
                };
                let two = matches!(h, Hard::Locks { k: 2, .. });
                let kind = format!("{h:?}")
                    .split([' ', '{'])
                    .next()
                    .unwrap()
                    .to_string();
                *kinds.entry((kind, two)).or_insert(0) += 1;
            }
            // Names of a row are never used twice.
            let row = &all[n / 3 * 3..=n];
            let names: Vec<&String> = row
                .iter()
                .flat_map(|c| c.programs.iter().map(|p| &p.name))
                .collect();
            let once: std::collections::HashSet<_> = names.iter().collect();
            assert_eq!(names.len(), once.len(), "boot {n}");
        }
        assert_eq!(kinds.remove(&("Scribe".to_string(), false)), Some(8));
        assert_eq!(kinds.len(), 8, "{kinds:?}");
        assert!(kinds.values().all(|k| *k == 2), "{kinds:?}");
    }
}

/// The databases stay within ticket 12's limits: at most 64 files, 1 MiB each, 4 MiB in all.
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r164_q1_proof_the_databases_stay_small() {
    for seed in ["small", "smaller", "smallest"] {
        let id = format!("proof-small-{seed}-{}", std::process::id());
        let exam = Exam::new(&id, seed, &[25]).unwrap();
        exam.lab.linux(&exam.work).unwrap();
        for folder in std::fs::read_dir(exam.lab.dir().join("folders")).unwrap() {
            let files = std::fs::read_dir(folder.unwrap().path()).unwrap();
            let sizes: Vec<u64> = files
                .map(|f| f.unwrap().metadata().unwrap().len())
                .collect();
            let (most, all) = (sizes.iter().max().unwrap(), sizes.iter().sum::<u64>());
            println!("{seed}: {} files, {most} bytes, {all} in all", sizes.len());
            // The journal of the largest one can be as large, while it is written.
            assert!(sizes.len() < 50 && *most < 700_000 && all < 3 << 20);
        }
    }
}

/// Ticket 25. "nanosleep is not there" was a bug of the reference itself: SQLite waits for a
/// lock with it.
#[rustfmt::skip]
const SQLITE: [Bug; 25] = [
    ("floating-point registers are not kept", "\"bne t0, t1, 3f\",", "\"j 3f\",", 25),
    ("fcsr is not kept", "\"frcsr t0\", \"sd t0, 536(a0)\",", "", 25),
    ("a copy has other floating-point registers", "c.f[10] = 0; c.pid = new_pid(); c.parent = PROCS[p.lead].pid;", "c.f[10] = 0; c.fs = [0; 33]; c.pid = new_pid(); c.parent = PROCS[p.lead].pid;", 25),
    ("the first use of a floating-point register ends the program", "2 if p.fp == 0 => p.fp = 1, ", "", 25),
    ("the heap keeps what it gave back", "if new < old { munmap(p, new, old - new); }\n    for at in (old..new).step_by(4096) {", "for at in (old..new).step_by(4096) { if slot(p.root, at, false).is_some_and(|s| unsafe { *s } != 0) { continue }", 25),
    ("the heap grows only by whole pages", "t.brk = to; to as isize }", "t.brk = page(to); t.brk as isize }", 25),
    ("mmap does not look at the address", "if flags == 0x32 { if want", "if false { if want", 25),
    ("nobody respects a lock", "if kind != 2 && other.is_some() { return -11 }", "", 25),
    ("a lock stays when its program has ended", "unhold(me.pid, None);", "", 25),
    ("a lock stays when the file is closed", "if let Kind::File(n) = OPEN[e].kind { unhold(PROCS[p.lead].pid, Some(n)) }", "", 25),
    ("readers lock each other out", "(h.alone || kind == 1)", "(h.alone || kind < 2)", 25),
    ("a part unlocked is all unlocked", "if h.from < from { hold(Hold { to: from, ..h }); } if h.to > to { hold(Hold { from: to, ..h }); }", "", 25),
    ("a lock ends one byte too late", "&& h.from < to && from < h.to &&", "&& h.from <= to && from <= h.to &&", 25),
    ("a writer's lock stays one when it only reads", "LOCKED[i] = NO_HOLD; if h.from < from", "if kind == 0 && h.alone { continue } LOCKED[i] = NO_HOLD; if h.from < from", 25),
    ("what was cut off comes back", "DATA[q][size % PAGE..].fill(0);", "", 25),
    ("ftruncate only makes longer", "f.size = size; commit(n);", "f.size = f.size.max(size); commit(n);", 25),
    ("ftruncate does not reach the disk", "f.size = size; commit(n);", "f.size = size;", 25),
    ("pread64 moves the position", "if a.file != 0 && a.place == usize::MAX {", "if a.file != 0 {", 25),
    ("a long pread64 begins again and again", "a.place + a.done }", "a.place }", 25),
    ("writev stops after one piece", "p.ask.total += a.len; next_piece(i)", "done(i, (a.total + a.done + n) as isize)", 25),
    ("the folder is not there", "79 => tell(p, p.f[12], 0o40755, 9000, 0)", "79 => -2", 25),
    ("a name that begins with / is not known", "if len > 0 && c(0) == b'/' { 1 }", "if false { 1 }", 25),
    ("the aux vector has no program headers", "3, table, 4, 56, 5, n,", "3, 0, 4, 56, 5, 0,", 25),
    ("nanosleep is not there", "op @ (101 | 115) => if op == 115 &&", "op @ 115 => if op == 115 &&", 25),
    ("every file is the same inode", "0o100644, id + 1, n)", "0o100644, 7, n)", 25),
];
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r164_q1_proof_bugs_of_ticket_25_first() {
    none_missed(25, &SQLITE[0..9]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r164_q1_proof_bugs_of_ticket_25_second() {
    none_missed(25, &SQLITE[9..17]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r164_q1_proof_bugs_of_ticket_25_third() {
    none_missed(25, &SQLITE[17..25]);
}

#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r163_s1_proof_the_reference_passes_23() {
    passes(&[23]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r163_s1_proof_linux_agrees_with_itself() {
    agrees(&[23]);
}
#[rustfmt::skip]
const SIGNALS: [Bug; 26] = [
    ("a handler's registers are not the program's", "Some(v) => p.f[i] = v, None => return stop", "Some(v) => if i != 11 { p.f[i] = v }, None => return stop", 23),
    ("the frame says where the next instruction is", "room[REGISTERS / 8] = p.f[0];", "room[REGISTERS / 8] = p.f[0] + if matches!(sig, 4 | 5 | 11) { 4 } else { 0 };", 23),
    ("a blocked signal is lost", "p.waits |= bit; if sig < 32 { p.about[sig] = about } if blocked { return }", "if blocked { return } p.waits |= bit; if sig < 32 { p.about[sig] = about }", 23),
    ("a blocked signal comes at once", "let due = p.waits & !p.mask;", "let due = p.waits;", 23),
    ("the highest number comes first", "let sig = due.trailing_zeros() as usize + 1; p.waits", "let sig = 64 - due.leading_zeros() as usize; p.waits", 23),
    ("a sleep goes on after the handler", "State::Sleep(_) | State::Suspend => p.f[10]", "State::Sleep(_) => return, State::Suspend => p.f[10]", 23),
    ("no wait begins again", "let again = flags & RESTART != 0;", "let again = false;", 23),
    ("every wait begins again", "let again = flags & RESTART != 0;", "let again = true;", 23),
    ("a timed futex begins again", "State::Futex(_, _, until, _) if until != usize::MAX => p.f[10] = -4isize as usize,", "", 23),
    ("the mask of rt_sigsuspend stays", "p.before.take().unwrap_or(p.mask)", "{ p.before = None; p.mask }", 23),
    ("the mask of the handler stays", "p.mask = from_user(p.root, at + MASK).unwrap_or(0) & !(1 << 8 | 1 << 18)", "let _ = MASK;", 23),
    ("the handler's set is not blocked", "p.mask |= more | if flags", "p.mask |= if flags", 23),
    ("a signal comes in its own handler", "if flags & NODEFER == 0 { 1 << (sig - 1) } else { 0 }", "0", 23),
    ("NODEFER is not known", "if flags & NODEFER == 0 { 1 << (sig - 1) } else { 0 }", "1 << (sig - 1)", 23),
    ("RESETHAND is not known", "if flags & RESETHAND != 0 { TEAMS[p.lead].acts[sig][0] = 0 }", "", 23),
    ("rt_sigsuspend looks for waiting signals too late", "if p.waits & !p.mask == 0 { p.state = State::Suspend; return true } -4", "p.state = State::Suspend; return true", 23),
    ("the address of a wrong access is not said", "p.waits |= bit; p.about[sig] = at; true }", "p.waits |= bit; let _ = at; p.about[sig] = 0; true }", 23),
    ("a wrong access may be ignored", "if team(p).acts[sig][0] < 2 || p.mask & bit != 0 { stop(\"killed\", sig); return false }", "if team(p).acts[sig][0] == 1 { p.f[0] += 4; return true } if team(p).acts[sig][0] < 1 { stop(\"killed\", sig); return false }", 23),
    ("a child has the signals that wait", "c.lead = i; c.clear = 0; c.waits = 0;", "c.lead = i; c.clear = 0;", 23),
    ("a child has no handlers", "TEAMS[i].alarm = 0;", "TEAMS[i].alarm = 0; TEAMS[i].acts = [[0; 3]; 65];", 23),
    ("a child's end is silent", "{ post(p, 17, me.pid) }", "{ let _ = (p, me.pid); }", 23),
    ("a clock rings once", "t.alarm = if t.every > 0 { now + t.every } else { 0 };", "t.alarm = 0;", 23),
    ("a clock rings for ever", "t.alarm = if t.every > 0 { now + t.every } else { 0 };", "t.alarm = now + t.every.max(20_000);", 23),
    ("a broken pipe always ends the program", "PROCS[i].state = State::Ready; post(i, 13, 0); continue 'scan }", "CUR = i; stop(\"killed\", 13); continue 'scan }", 23),
    ("a signal that does nothing interrupts", "if nothing && !blocked { return } if handler == 0", "if nothing && !blocked { if let State::Sleep(_) = p.state { p.f[10] = -4isize as usize; p.state = State::Ready } return } if handler == 0", 23),
    ("signal 9 can be changed", "|| new != 0 && (sig == 9 || sig == 19)", "", 23),
];
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r163_s1_proof_bugs_of_ticket_23_first() {
    none_missed(23, &SIGNALS[0..9]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r163_s1_proof_bugs_of_ticket_23_second() {
    none_missed(23, &SIGNALS[9..18]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r163_s1_proof_bugs_of_ticket_23_third() {
    none_missed(23, &SIGNALS[18..26]);
}
/// Ticket 24. "a copy finds no room" was a bug of the reference itself, found by this ticket.
#[rustfmt::skip]
const PAGING: [Bug; 21] = [
    ("a full disk stops the machine", "let Some(d) = room() else { full = true; continue };", "let d = room().unwrap();", 24),
    ("each page that comes back starts the time again", "0x54494D45, 0, DUE, 0", "0x54494D45, 0, time() + 10_000, 0", 24),
    ("a copy finds no room", "while spare() < need { let was = spare(); evict(); if spare() <= was { break } }", "let _ = need;", 24),
    ("no page goes to the disk", "if ROOM > 0 && NEST == 0 { if spare() < FEW { evict() }", "if ROOM > 0 && NEST == 0 {", 24),
    ("a call that points to the disk is a bad address", "while i < len { if user(root, at.wrapping_add(i), need).is_none()", "while i < len { if slot(root, at.wrapping_add(i), false).is_none_or(|s| away(unsafe { *s })) || user(root, at.wrapping_add(i), need).is_none()", 24),
    ("munmap keeps the place on the disk", "if away(*s) { left(*s >> 10) } if *s & (V | HELD) != 0 { free(*s >> 10 << 12) } *s = 0;", "if *s & (V | HELD) != 0 { free(*s >> 10 << 12) } *s = 0;", 24),
    ("madvise forgets the pages on the disk", "if away(e) { left(e >> 10); *s = ASKED | rights(e) }", "", 24),
    ("a program that ends keeps its places", "if level == 0 && away(e) { left(e >> 10) } if", "if", 24),
    ("a place is free when the first copy has left it", "PLACES[d] -= 1; if PLACES[d] == 0 && d < LOOK { LOOK = d }", "PLACES[d] = 0; if d < LOOK { LOOK = d }", 24),
    ("a copy does not get what is on the disk", "    if level == 0 && away(e) { PLACES[e >> 10] += 1 }\n", "    if level == 0 && away(e) { *new = ASKED | rights(e); continue }\n", 24),
    ("a page comes back with all rights", "v & (R | X) | if v & W != 0 { AD & !D } else { AD };", "R | W | AD;", 24),
    ("a page comes back read-only", "v & (R | X) | if v & W != 0 { AD & !D } else { AD };", "v & (R | X) | AD;", 24),
    ("mprotect loses the page on the disk", "if away(*s) { *s >> 10 << 10 | ASKED | AWAY | to }", "if away(*s) { ASKED | to }", 24),
    ("a changed page keeps its old place", "if p >= RAM && USERS[(p - RAM) >> 12] == 1 { forget(p) }\n            *s = if mine(e)", "\n            *s = if USERS[(p.max(RAM) - RAM) >> 12] == 1 || mine(e)", 24),
    ("a closed page comes back open", "*e = d << 10 | AWAY | ASKED | rights(*e); free(q) };", "*e = d << 10 | AWAY | ASKED | R | W; free(q) };", 24),
    ("a page in memory keeps its place on a full disk", "    if again { for k in 0..PLACE.len() {\n&&\nelse { full = true; continue };", "    if again { return None } if again { for k in 0..PLACE.len() {\n&&\nelse { break };", 24),
    ("half of the page comes back", "copy(PROCS[s].root, BUFFER + 4096, 0, p, 4096); (PINS, PIN)", "copy(PROCS[s].root, BUFFER + 4096, 0, p, 2048); (PINS, PIN)", 24),
    ("the wrong page of a batch is written", "BUFFER + (n + 1) * 4096, 4096); n += 1", "BUFFER + (n / 31 * 30 + n % 31 + 1) * 4096, 4096); n += 1", 24),
    ("swap does not look past 7 sectors", "let c = (all - done).min(7);", "let c = (all - done).min(7); if done > 200 { break }", 24),
    ("new pages take the last room", "if spare() < LEAST { return None } }", "}", 24),
    ("the disk has one place less than swap says", "BUFFER = at; ROOM = places.min(MOST);", "BUFFER = at; ROOM = (places + 1).min(MOST);", 24),
];
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r163_s2_proof_the_reference_passes_24() {
    passes(&[24]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r163_s2_proof_linux_agrees_with_itself() {
    agrees(&[24]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r163_s2_proof_bugs_of_ticket_24_first() {
    none_missed(24, &PAGING[0..6]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r163_s2_proof_bugs_of_ticket_24_second() {
    none_missed(24, &PAGING[6..12]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r163_s2_proof_bugs_of_ticket_24_third() {
    none_missed(24, &PAGING[12..17]);
}
#[test]
#[ignore = "needs the sdb-os image; scripts/os-proofs.sh"]
fn r163_s2_proof_bugs_of_ticket_24_fourth() {
    none_missed(24, &PAGING[17..]);
}
