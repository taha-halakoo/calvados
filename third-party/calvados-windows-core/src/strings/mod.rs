//! windows-strings' pointer string types and literals, for non-Windows targets (Calvados):
//! `PCSTR`, `PCWSTR`, `PSTR`, `PWSTR`, `s!` and `w!`. `BSTR` and `HSTRING` need Windows'
//! allocators and are left out.

use alloc::string::String;

mod decode;
use decode::*;

mod literals;
pub use literals::*;

mod pcstr;
pub use pcstr::*;

mod pcwstr;
pub use pcwstr::*;

mod pstr;
pub use pstr::*;

mod pwstr;
pub use pwstr::*;

// `PCSTR` is a transparent `*const u8`: the C library's own `strlen`.
#[allow(suspicious_runtime_symbol_definitions)]
unsafe extern "C" {
    fn strlen(s: PCSTR) -> usize;
}
