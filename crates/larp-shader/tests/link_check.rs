//! Whether the title's vertex (or mesh) and pixel shaders link on Metal once translated:
//! Metal matches a pixel shader's inputs to the previous stage's outputs by semantic and
//! wants the same type and width (`emit::container::host_interface_types`). Reads the
//! pipelines a run recorded (larp-gpu's `created-pipelines.bin` and `created-shaders.bin`,
//! in the folder `LARP_LINK_CHECK_DIR`), translates each pair, and counts the pixel inputs
//! that would not link, by reason; the same for the title's own signatures, for
//! comparison. Ignored unless asked for:
//!
//! `LARP_LINK_CHECK_DIR=~/Games/calvados/cache/pipelines cargo test --release -p larp-shader --test link_check -- --ignored --nocapture`

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Mutex;

#[cfg(target_os = "macos")]
#[unsafe(no_mangle)]
extern "win64" fn LoadLibraryW(_name: *const u16) -> usize {
    0
}

#[cfg(target_os = "macos")]
#[unsafe(no_mangle)]
extern "win64" fn GetProcAddress(_module: usize, _name: *const u8) -> usize {
    0
}

const STAGES: [&str; 8] = ["vertex", "pixel", "domain", "hull", "geometry", "compute", "amplification", "mesh"];

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

/// Length-prefixed bodies after an 8-byte tag.
fn bodies(bytes: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut at = 8;
    while at + 4 <= bytes.len() {
        let len = u32_at(bytes, at) as usize;
        if at + 4 + len > bytes.len() {
            break;
        }
        out.push(&bytes[at + 4..at + 4 + len]);
        at += 4 + len;
    }
    out
}

/// What an element says: component type, width, and the components written (an output)
/// or read (an input), counted from its first.
type Element = (u32, u32, u8, (u32, u32));

/// (name upper-cased, index) -> [`Element`], for the arbitrary elements of signature part
/// `fourcc` of a DXBC container.
fn elements(container: &[u8], fourcc: &[u8; 4]) -> Option<HashMap<(String, u32), Element>> {
    let d = &container[container.windows(4).position(|w| w == b"DXBC")?..];
    let n = u32_at(d, 28) as usize;
    for k in 0..n {
        let off = u32_at(d, 32 + 4 * k) as usize;
        if &d[off..off + 4] != fourcc {
            continue;
        }
        let p = &d[off + 8..];
        let (count, base) = (u32_at(p, 0) as usize, u32_at(p, 4) as usize);
        let mut out = HashMap::new();
        for i in 0..count {
            let e = base + 32 * i;
            let name_at = u32_at(p, e + 4) as usize;
            let end = p[name_at..].iter().position(|&b| b == 0)? + name_at;
            let name = String::from_utf8_lossy(&p[name_at..end]).to_uppercase();
            let (sv, comp, mask, rw) = (u32_at(p, e + 12), u32_at(p, e + 16), p[e + 24], p[e + 25]);
            if sv != 0 {
                continue;
            }
            // An output's byte is the components never written; an input's, those read.
            let touched = if fourcc == b"ISG1" { rw & mask } else { mask & !rw };
            out.insert((name, u32_at(p, e + 8)), (comp, mask.count_ones(), touched >> mask.trailing_zeros().min(7), (u32_at(p, e + 20), mask.trailing_zeros())));
        }
        return Some(out);
    }
    Some(HashMap::new())
}

/// Counts the pixel inputs that would not link, by reason, into `why`.
fn link(
    producer: &HashMap<(String, u32), Element>,
    pixel: &HashMap<(String, u32), Element>,
    why: &mut BTreeMap<&'static str, u64>,
) -> bool {
    let mut ok = true;
    for (key, &(comp, cols, read, place)) in pixel {
        let reason = match producer.get(key) {
            None if read == 0 => "declared, not read, not written",
            None => "not written by the previous stage",
            Some(&(c, _, _, _)) if c != comp => "another type",
            Some(&(_, w, _, _)) if w != cols => "another width",
            Some(&(_, _, written, _)) if read & !written != 0 => "a component read that is never written",
            Some(&(_, _, _, at)) if at != place => "another register or column",
            Some(_) => continue,
        };
        *why.entry(reason).or_default() += 1;
        ok = false;
    }
    ok
}

#[test]
#[ignore]
fn title_pairs_link() {
    let Ok(dir) = std::env::var("LARP_LINK_CHECK_DIR") else {
        eprintln!("LARP_LINK_CHECK_DIR not set");
        return;
    };
    let dir = std::path::Path::new(&dir);
    let shaders_file = std::fs::read(dir.join("created-shaders.bin")).expect("created-shaders.bin");
    let pipes_file = std::fs::read(dir.join("created-pipelines.bin")).expect("created-pipelines.bin");
    let containers: HashMap<String, &[u8]> =
        bodies(&shaders_file).into_iter().map(|c| (blake3::hash(c).to_hex()[..16].to_owned(), c)).collect();
    // The distinct (producer, pixel) pairs.
    let mut pairs: HashSet<(String, String)> = HashSet::new();
    for body in bodies(&pipes_file) {
        let mut at = 1;
        let (mut producer, mut pixel) = (None, None);
        for _ in 0..body[0] {
            let stage = STAGES.get(usize::from(body[at])).copied().unwrap_or("?");
            let hash = format!("{:016x}", u64::from_le_bytes(body[at + 1..at + 9].try_into().unwrap()));
            at += 9;
            match stage {
                "vertex" | "mesh" => producer = Some(hash),
                "pixel" => pixel = Some(hash),
                _ => {}
            }
        }
        if let (Some(a), Some(b)) = (producer, pixel) {
            pairs.insert((a, b));
        }
    }
    // `LARP_LINK_CHECK_ONLY=<hash,hash,...>`: only these shaders (and the pairs of them both).
    if let Ok(only) = std::env::var("LARP_LINK_CHECK_ONLY") {
        let only: HashSet<String> = only.split(',').map(str::to_owned).collect();
        pairs.retain(|(a, b)| only.contains(a) && only.contains(b));
    }
    let wanted: Vec<String> =
        pairs.iter().flat_map(|(a, b)| [a.clone(), b.clone()]).collect::<HashSet<_>>().into_iter().collect();
    eprintln!("{} pairs, {} shaders to translate", pairs.len(), wanted.len());
    // Translated on every core.
    let translated: Mutex<HashMap<String, Vec<u8>>> = Mutex::new(HashMap::new());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(hash) = wanted.get(i) else { break };
                    let Some(c) = containers.get(hash) else { continue };
                    if let Ok(Ok(h)) = std::panic::catch_unwind(|| larp_shader::emit::translate(c)) {
                        translated.lock().unwrap().insert(hash.clone(), h.dxil);
                    }
                }
            });
        }
    });
    let translated = translated.into_inner().unwrap();
    eprintln!("{} translated", translated.len());
    // `LARP_LINK_CHECK_DUMP_ALL=<folder>`: every translated shader, as `<hash>.dxil`
    // (to put through D3DMetal's converter offline).
    if let Ok(out) = std::env::var("LARP_LINK_CHECK_DUMP_ALL") {
        std::fs::create_dir_all(&out).unwrap();
        for (hash, dxil) in &translated {
            std::fs::write(format!("{out}/{hash}.dxil"), dxil).unwrap();
        }
        let list: String = pairs.iter().map(|(a, b)| format!("{a} {b}\n")).collect();
        std::fs::write(format!("{out}/pairs.txt"), list).unwrap();
        // With `LARP_LINK_CHECK_MESH_COMPUTE=1`, each mesh program also as the compute
        // program of the mesh fallback, as `<hash>.cs.dxil`.
        if std::env::var("LARP_LINK_CHECK_MESH_COMPUTE").is_ok_and(|v| v == "1") {
            let mut n = 0;
            for (hash, dxil) in &translated {
                // Mesh programs: those with a primitive signature.
                if !dxil.windows(4).any(|w| w == b"PSG1") {
                    continue;
                }
                let c = &containers[hash];
                if let Ok(Ok(h)) =
                    std::panic::catch_unwind(|| larp_shader::emit::translate_mesh_as_compute(c))
                    && h.stage == larp_shader::native::HwStage::Cs
                {
                    std::fs::write(format!("{out}/{hash}.cs.dxil"), h.dxil).unwrap();
                    n += 1;
                }
            }
            eprintln!("dumped {n} mesh programs as compute programs");
            // And each mesh pair's fetch vertex program, as `<mesh>.<pixel>.fetch.dxil`.
            let mut n = 0;
            for (a, b) in &pairs {
                let (Some(ms), Some(ps)) = (translated.get(a), translated.get(b)) else { continue };
                if !ms.windows(4).any(|w| w == b"PSG1") {
                    continue;
                }
                match larp_shader::emit::mesh_fetch_vs(ms, Some(ps)) {
                    Ok(h) => {
                        std::fs::write(format!("{out}/{a}.{b}.fetch.dxil"), h.dxil).unwrap();
                        n += 1;
                    }
                    Err(e) => eprintln!("fetch {a} {b}: {e}"),
                }
            }
            eprintln!("dumped {n} fetch vertex programs");
        }
        eprintln!("dumped {} shaders to {out} (pairs in pairs.txt)", translated.len());
    }
    let (mut title_why, mut host_why) = (BTreeMap::new(), BTreeMap::new());
    let (mut title_bad, mut host_bad, mut checked) = (0, 0, 0);
    let mut dumped = 0;
    for (a, b) in &pairs {
        let (Some(ta), Some(tb), Some(ca), Some(cb)) =
            (translated.get(a), translated.get(b), containers.get(a), containers.get(b))
        else {
            continue;
        };
        checked += 1;
        let title_ok = link(
            &elements(ca, b"OSG1").unwrap_or_default(),
            &elements(cb, b"ISG1").unwrap_or_default(),
            &mut title_why,
        );
        let host_ok = link(
            &elements(ta, b"OSG1").unwrap_or_default(),
            &elements(tb, b"ISG1").unwrap_or_default(),
            &mut host_why,
        );
        // `LARP_LINK_CHECK_DUMP=<folder>`: the pairs whose pixel shader reads exactly the
        // inputs `LARP_LINK_CHECK_INPUTS` names (comma-separated, e.g. TEXCOORD3,COLOR0),
        // translated, as `<vertex>.vs.dxil` and `<pixel>.ps.dxil`.
        if let (Ok(out), Ok(names)) = (std::env::var("LARP_LINK_CHECK_DUMP"), std::env::var("LARP_LINK_CHECK_INPUTS")) {
            let mut want: Vec<String> = names.split(',').map(str::to_owned).collect();
            want.sort();
            let mut have: Vec<String> = elements(tb, b"ISG1").unwrap_or_default().keys().map(|(n, i)| format!("{n}{i}")).collect();
            have.sort();
            if have == want && dumped < 4 {
                dumped += 1;
                std::fs::create_dir_all(&out).unwrap();
                std::fs::write(format!("{out}/{a}.vs.dxil"), ta).unwrap();
                std::fs::write(format!("{out}/{b}.ps.dxil"), tb).unwrap();
                eprintln!("dumped {a} + {b}");
            }
        }
        title_bad += u32::from(!title_ok);
        host_bad += u32::from(!host_ok);
    }
    eprintln!("pairs checked: {checked}");
    eprintln!("title's signatures: {title_bad} pairs would not link; pixel inputs by reason: {title_why:?}");
    eprintln!("translated:         {host_bad} pairs would not link; pixel inputs by reason: {host_why:?}");
}
