//! R165 V1: how many instructions a finished kernel needs for a few things. Only shown beside
//! the points: nothing here can change one.
use super::cases::{Case, Order, Server};
use super::lab::{Built, Lab};
use super::programs::Program;
use crate::sandbox::docker::InfraError;
use std::path::Path;

const PROGRAM: &str = include_str!("lab/speed.rs");

/// The figures, in the order of `KIND` in the program.
pub const FIGURES: [&str; 6] = [
    "message of 64 bytes and its answer",
    "message of 4096 bytes and its answer",
    "copy of a small program that ends",
    "copy of a program with 1 MiB that ends",
    "read of 4096 bytes from a file",
    "turn to another program",
];
const FILE: usize = 4;

/// One boot for each figure.
fn work() -> Vec<(u32, Vec<Case>)> {
    (0..FIGURES.len())
        .map(|kind| {
            let source = PROGRAM.replace(
                "const KIND: usize = 0;",
                &format!("const KIND: usize = {kind};"),
            );
            let name = format!("speed{kind}");
            let server = (kind == FILE).then_some(Server::Own);
            let case = Case {
                init: format!(
                    "{}run {name}\n",
                    if server.is_some() {
                        "server files\n"
                    } else {
                        ""
                    }
                ),
                programs: vec![Program {
                    name,
                    steps: Vec::new(),
                    source,
                }],
                files: Vec::new(),
                order: Order::Turn,
                server,
                disk: None,
                cores: 1,
                screen: None,
                counted: "",
            };
            // Tickets of their own: a boot that hangs ends only its ticket's others.
            (FIRST + kind as u32, vec![case])
        })
        .collect()
}
const FIRST: u32 = 900;

/// The kernel in this workspace, measured: `None` for what it cannot do.
pub fn measure(run_id: &str, workdir: &Path) -> Result<[Option<u64>; 6], InfraError> {
    let (lab, work) = (Lab::new(run_id)?, work());
    let mut figures = [None; 6];
    if let Built::Failed(_) = lab.build(workdir)? {
        return Ok(figures);
    }
    let files = lab.server(workdir, "files")?.is_none();
    // This compiles the programs too; what they cost on Linux is of no use.
    lab.linux(&work)?;
    let boots = lab.boot(&work, &|c| files || c.server.is_none())?;
    for (figure, boot) in figures.iter_mut().zip(&boots) {
        let Some(boot) = &boot[0] else { continue };
        let text = String::from_utf8_lossy(&boot.serial).into_owned();
        *figure = text
            .lines()
            .find_map(|l| l.split_once(": cost ")?.1.trim().parse().ok());
    }
    Ok(figures)
}
