//! D3DMetal's no-op pipeline reports, out of the way: D3DMetal prints a line (or two) on stdout
//! for every pipeline it cannot make and marks a no-op ("Failed to create pipeline state ...",
//! "Failed to compile ... function", "marking PSO(n) as no-op"), thousands in a run of GTA VI
//! (Apple's compiler crashing on large mesh shaders, `XPC_ERROR_CONNECTION_INTERRUPTED`; see
//! docs/calvados/STATUS.md). Those lines go whole to `~/Games/calvados/d3dmetal-noops.log`, and
//! every 10 s with new ones a single summary line takes their place. Every other line of stdout
//! passes as it was. `CALVADOS_D3DMETAL_LOG=all` leaves stdout as it is.
//!
//! How: stdout (fd 1) becomes a pipe before D3DMetal is loaded; a thread reads it line by line and
//! writes on to the original stdout.

use std::io::{BufRead, BufReader, Write};
use std::os::fd::FromRawFd;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Default)]
struct Counts {
    xpc: u64,
    mesh_size: u64,
    compile: u64,
    link: u64,
    stage: u64,
    other: u64,
}

impl Counts {
    fn total(&self) -> u64 {
        self.xpc + self.mesh_size + self.compile + self.link + self.stage + self.other
    }
}

static COUNTS: Mutex<(Counts, u64)> = Mutex::new((Counts { xpc: 0, mesh_size: 0, compile: 0, link: 0, stage: 0, other: 0 }, 0));

/// One of D3DMetal's no-op report lines (the ones that are not the final "marking" line too).
fn is_report(line: &str) -> bool {
    line.contains("marking PSO(")
        || line.starts_with("[CompileGraphicsPipelineStages:")
        || line.starts_with("[CompileAndLinkStage:")
        || line.starts_with("[D3DMGraphicsPipelineState:")
}

fn count(line: &str) {
    if !line.contains("marking PSO(") {
        return;
    }
    let mut c = COUNTS.lock().unwrap_or_else(|e| e.into_inner());
    let k = &mut c.0;
    if line.contains("XPC_ERROR") {
        k.xpc += 1;
    } else if line.contains("Total mesh size") {
        k.mesh_size += 1;
    } else if line.contains("mismatching") {
        k.link += 1;
    } else if line.contains("Failed to compile a pipeline") {
        k.compile += 1;
    } else {
        k.other += 1;
    }
}

/// Puts the filter in place; before D3DMetal is loaded. Not for the convert-check helpers.
pub fn start() {
    if std::env::var("CALVADOS_D3DMETAL_LOG").is_ok_and(|v| v == "all") {
        return;
    }
    let path = crate::host::drives_root()
        .parent()
        .map(|d| d.join("d3dmetal-noops.log"))
        .unwrap_or_else(|| "d3dmetal-noops.log".into());
    let Ok(mut file) = std::fs::File::create(&path) else {
        return;
    };
    let mut fds = [0; 2];
    // SAFETY: plain pipe and descriptor duplication on our own descriptors.
    let original = unsafe {
        if libc::pipe(fds.as_mut_ptr()) != 0 {
            return;
        }
        let original = libc::dup(1);
        if original < 0 || libc::dup2(fds[1], 1) < 0 {
            return;
        }
        libc::close(fds[1]);
        original
    };
    eprintln!(
        "calvados: D3DMetal's no-op pipeline reports go to {} (a summary here every 10 s; CALVADOS_D3DMETAL_LOG=all for all of them)",
        path.display()
    );
    // SAFETY: descriptors we own from here on.
    let (reader, mut out) = unsafe { (std::fs::File::from_raw_fd(fds[0]), std::fs::File::from_raw_fd(original)) };
    let _ = std::thread::Builder::new().name("calvados: stdout".into()).spawn(move || {
        let mut said = Instant::now();
        for line in BufReader::new(reader).split(b'\n') {
            let Ok(line) = line else { break };
            let text = String::from_utf8_lossy(&line);
            if is_report(&text) {
                let _ = file.write_all(&line);
                let _ = file.write_all(b"\n");
                count(&text);
            } else {
                let _ = out.write_all(&line);
                let _ = out.write_all(b"\n");
            }
            if said.elapsed() >= Duration::from_secs(10) {
                said = Instant::now();
                summary(&mut out);
            }
        }
    });
}

/// The summary line, when there are new reports since the last one.
fn summary(out: &mut std::fs::File) {
    let mut c = COUNTS.lock().unwrap_or_else(|e| e.into_inner());
    let total = c.0.total();
    if total == c.1 {
        return;
    }
    let new = total - c.1;
    c.1 = total;
    let k = &c.0;
    let _ = writeln!(
        out,
        "calvados: D3DMetal made {new} more pipelines no-ops ({total} so far: Apple's compiler crashing {}, mesh over 32 KiB {}, compile {}, link {}, other {}); lines in d3dmetal-noops.log",
        k.xpc, k.mesh_size, k.compile, k.link, k.other + k.stage
    );
}
