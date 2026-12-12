// Ported from larp-hle (crates/larp-hle/src/modules/xgame.rs): extern "win64", host title info, macOS relaunch.
//! The title's own id (from its manifest), which runtime areas exist, and
//! game invites and events. Offline no invite arrives and events go
//! nowhere.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::{CStr, OsStr, OsString, c_char, c_void};
use std::path::Path;

use super::runtime::{
    Guid, HRESULT, Interface, Methods, Object, S_OK, add_ref, missing, put, text, token,
};
use super::title as title_info;

/// Title id and launching another title.
pub const TITLE_PROVIDER: Guid = Guid::new(
    0x973a_344e,
    0x24bf,
    0x4d0f,
    [0x84, 0x57, 0x56, 0xc5, 0x34, 0x89, 0x2b, 0x29],
);
/// As Minecraft (2022) asks for it.
pub const TITLE_IID: Guid = Guid::new(
    0x2549_f142,
    0x6419,
    0x4a06,
    [0x97, 0xb5, 0x93, 0x1a, 0xab, 0x7c, 0x2f, 0x34],
);
/// Feature checks; the interface id is the provider's, as for the next two.
pub const FEATURES: Guid = Guid::new(
    0x8836_fe87,
    0xedb9,
    0x4fe3,
    [0x8d, 0xad, 0x05, 0xf0, 0xd2, 0xcd, 0x5b, 0x40],
);
pub const INVITES: Guid = Guid::new(
    0x0651_aae2,
    0x4012,
    0x4077,
    [0xbf, 0x84, 0x8b, 0x90, 0x97, 0x09, 0x0e, 0x2c],
);
pub const EVENTS: Guid = Guid::new(
    0xbbfb_dcc7,
    0xbfe7,
    0x409b,
    [0xa5, 0xca, 0xed, 0xf0, 0x54, 0x96, 0x0b, 0x4d],
);

pub static TITLE_OBJECT: Object = Object::new("title", &TITLE_VTABLE);
pub static FEATURES_OBJECT: Object = Object::new("features", &FEATURES_VTABLE);
pub static INVITES_OBJECT: Object = Object::new("invites", &INVITES_VTABLE);
pub static EVENTS_OBJECT: Object = Object::new("events", &EVENTS_VTABLE);

pub const INTERFACES: &[Interface] = &[
    (TITLE_PROVIDER, TITLE_IID, &TITLE_OBJECT),
    (FEATURES, FEATURES, &FEATURES_OBJECT),
    (INVITES, INVITES, &INVITES_OBJECT),
    (EVENTS, EVENTS, &EVENTS_OBJECT),
];

type This = *const Object;

extern "win64" fn title_id(_: This, out: *mut u32) -> HRESULT {
    put(out, title_info::title().id)
}

/// As documented: the title ends and starts again in a new process; this
/// never returns. An Xbox path such as `G:\game_scarlett_master.exe` (from
/// `GetModuleFileNameA`) maps to the host path under the title's folder.
extern "win64" fn launch_new_game(
    _: This,
    exe: *const c_char,
    args: *const c_char,
    _user: *const c_void,
) {
    let (exe, args) = (text(exe).unwrap_or_default(), text(args).unwrap_or_default());
    tracing::info!(exe, args, "XLaunchNewGame: relaunching");
    eprintln!("calvados: XLaunchNewGame(exe={exe:?}, args={args:?}): relaunching");
    let current = title_info::main_image()
        .and_then(title_info::image_path)
        .unwrap_or_default();
    let target = (!exe.is_empty()).then(|| super::host_path(&exe));
    let ours: Vec<_> = std::env::args_os().skip(1).collect();
    let command = relaunch_args(ours, current.as_os_str(), target.as_deref(), &args);
    larp_gpu::pipeline::save_pipeline_cache();
    super::ucrt::flush_all();
    match std::env::current_exe().and_then(|me| std::process::Command::new(me).args(&command).spawn()) {
        Ok(child) => tracing::info!(pid = child.id(), ?command, "relaunch: started"),
        Err(e) => eprintln!("calvados: XLaunchNewGame relaunch failed: {e}"),
    }
    std::process::exit(0);
}

/// Our own arguments for the relaunch: the title's executable replaced by
/// `exe` (mapped to a host path), earlier title arguments dropped, `args`
/// after `--`.
fn relaunch_args(
    ours: Vec<OsString>,
    current: &OsStr,
    exe: Option<&Path>,
    args: &str,
) -> Vec<OsString> {
    let mut out: Vec<_> = ours.into_iter().take_while(|a| a != "--").collect();
    if let Some(exe) = exe
        && let Some(slot) = out.iter_mut().find(|a| a.as_os_str() == current)
    {
        *slot = exe.as_os_str().to_owned();
    }
    if !args.trim().is_empty() {
        out.push("--".into());
        out.extend(args.split_whitespace().map(Into::into));
    }
    out
}

/// Runtime areas by number, in the public feature list's order, that we
/// serve: accessibility (0), app capture (1), async calls and providers
/// (2, 3), display (4), game (5), invites (6), game saves (7), game UI (8),
/// launcher (9), networking (10), packages (11), persistent local storage
/// (12), speech synthesis (13), store (14), system (15), task queues (16),
/// users (18), error reports (19), game events (20). Not threads (17) or
/// game streaming (21).
const AVAILABLE: [u32; 20] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 18, 19, 20,
];

extern "win64" fn is_feature_available(_: This, feature: u32) -> bool {
    AVAILABLE.contains(&feature)
}

/// Nothing raises these events offline, so the callback never runs.
extern "win64" fn register(
    _: This,
    _queue: *const c_void,
    _context: *mut c_void,
    _callback: *const c_void,
    out: *mut u64,
) -> HRESULT {
    put(out, token())
}
extern "win64" fn unregister(_: This, _token: u64, _wait: bool) -> bool {
    true
}

/// Accepted and dropped; the name goes to the trace log.
extern "win64" fn write_event(
    _: This,
    _user: *const c_void,
    _service_config: *const c_char,
    _session: *const c_char,
    name: *const c_char,
    _dimensions: *const c_char,
    _measurements: *const c_char,
) -> HRESULT {
    if !name.is_null() {
        // SAFETY: a non-null name is a NUL-terminated string.
        let name = unsafe { CStr::from_ptr(name) }.to_string_lossy();
        tracing::trace!(%name, "game event: dropped");
    }
    S_OK
}

static TITLE_VTABLE: Methods<5> = Methods([
    missing::<0> as *const (),
    add_ref as *const (),
    add_ref as *const (),
    title_id as *const (),        // 0x18
    launch_new_game as *const (), // 0x20
]);

static FEATURES_VTABLE: Methods<4> = Methods([
    missing::<0> as *const (),
    add_ref as *const (),
    add_ref as *const (),
    is_feature_available as *const (), // 0x18
]);

static INVITES_VTABLE: Methods<5> = Methods([
    missing::<0> as *const (),
    add_ref as *const (),
    add_ref as *const (),
    register as *const (),   // 0x18
    unregister as *const (), // 0x20
]);

static EVENTS_VTABLE: Methods<4> = Methods([
    missing::<0> as *const (),
    add_ref as *const (),
    add_ref as *const (),
    write_event as *const (), // 0x18
]);
