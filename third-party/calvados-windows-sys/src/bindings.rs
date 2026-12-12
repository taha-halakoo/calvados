#![allow(
    non_snake_case,
    non_upper_case_globals,
    non_camel_case_types,
    dead_code,
    clippy::all
)]

pub mod Windows {
    pub mod Wdk {
        pub mod System {
            pub mod SystemServices {
                pub const MEM_COMMIT: u32 = 4096u32;
                pub const MEM_DECOMMIT: u32 = 16384u32;
                pub const MEM_MAPPED: u32 = 262144u32;
                pub const MEM_RELEASE: u32 = 32768u32;
                pub const MEM_RESERVE: u32 = 8192u32;
                pub const MEM_RESET: u32 = 524288u32;
                pub const PAGE_EXECUTE_READ: u32 = 32u32;
                pub const PAGE_EXECUTE_READWRITE: u32 = 64u32;
                pub const PAGE_GUARD: u32 = 256u32;
                pub const PAGE_NOACCESS: u32 = 1u32;
                pub const PAGE_READONLY: u32 = 2u32;
                pub const PAGE_READWRITE: u32 = 4u32;
                pub const PAGE_WRITECOMBINE: u32 = 1024u32;
            }
        }
    }
    pub mod Win32 {
        pub mod Foundation {
            windows_link::link!("kernel32.dll" "win64" fn CloseHandle(hobject : HANDLE) -> windows_sys::core::BOOL);
            windows_link::link!("kernel32.dll" "win64" fn LocalFree(hmem : HLOCAL) -> HLOCAL);
            pub const EXCEPTION_ACCESS_VIOLATION: NTSTATUS = 0xC0000005_u32 as _;
            pub const EXCEPTION_IN_PAGE_ERROR: NTSTATUS = 0xC0000006_u32 as _;
            pub type FARPROC = Option<unsafe extern "win64" fn() -> isize>;
            #[repr(C)]
            #[derive(Clone, Copy, Default)]
            pub struct FILETIME {
                pub dwLowDateTime: u32,
                pub dwHighDateTime: u32,
            }
            pub type HANDLE = *mut core::ffi::c_void;
            pub type HINSTANCE = *mut core::ffi::c_void;
            pub type HLOCAL = *mut core::ffi::c_void;
            pub type HMODULE = *mut core::ffi::c_void;
            pub const INVALID_HANDLE_VALUE: HANDLE = -1i32 as _;
            pub type NTSTATUS = i32;
            #[repr(C)]
            #[derive(Clone, Copy, Default)]
            pub struct SYSTEMTIME {
                pub wYear: u16,
                pub wMonth: u16,
                pub wDayOfWeek: u16,
                pub wDay: u16,
                pub wHour: u16,
                pub wMinute: u16,
                pub wSecond: u16,
                pub wMilliseconds: u16,
            }
            pub type WAIT_EVENT = u32;
            pub const WAIT_OBJECT_0: WAIT_EVENT = 0u32;
            pub const WAIT_TIMEOUT: WAIT_EVENT = 258u32;
            pub type WIN32_ERROR = u32;
        }
        pub mod Security {
            #[repr(C)]
            #[derive(Clone, Copy)]
            pub struct SECURITY_ATTRIBUTES {
                pub nLength: u32,
                pub lpSecurityDescriptor: *mut core::ffi::c_void,
                pub bInheritHandle: windows_sys::core::BOOL,
            }
            impl Default for SECURITY_ATTRIBUTES {
                fn default() -> Self {
                    unsafe { core::mem::zeroed() }
                }
            }
        }
        pub mod System {
            pub mod Diagnostics {
                pub mod Debug {
                    windows_link::link!("kernel32.dll" "win64" fn AddVectoredExceptionHandler(first : u32, handler : PVECTORED_EXCEPTION_HANDLER) -> *mut core::ffi::c_void);
                    windows_link::link!("kernel32.dll" "win64" fn ReadProcessMemory(hprocess : super::super::super::Foundation:: HANDLE, lpbaseaddress : *const core::ffi::c_void, lpbuffer : *mut core::ffi::c_void, nsize : usize, lpnumberofbytesread : *mut usize) -> windows_sys::core::BOOL);
                    windows_link::link!("kernel32.dll" "win64" fn RtlCaptureStackBackTrace(framestoskip : u32, framestocapture : u32, backtrace : *mut *mut core::ffi::c_void, backtracehash : *mut u32) -> u16);
                    #[cfg(any(target_arch = "arm64ec", target_arch = "x86_64"))]
                    windows_link::link!("kernel32.dll" "win64" fn RtlLookupFunctionEntry(controlpc : u64, imagebase : *mut u64, historytable : *mut UNWIND_HISTORY_TABLE) -> *mut IMAGE_RUNTIME_FUNCTION_ENTRY);
                    #[cfg(target_arch = "aarch64")]
                    windows_link::link!("kernel32.dll" "win64" fn RtlLookupFunctionEntry(controlpc : usize, imagebase : *mut usize, historytable : *mut UNWIND_HISTORY_TABLE) -> *mut IMAGE_ARM64_RUNTIME_FUNCTION_ENTRY);
                    #[cfg(any(target_arch = "arm64ec", target_arch = "x86_64"))]
                    windows_link::link!("kernel32.dll" "win64" fn RtlVirtualUnwind(handlertype : RTL_VIRTUAL_UNWIND_HANDLER_TYPE, imagebase : u64, controlpc : u64, functionentry : *const IMAGE_RUNTIME_FUNCTION_ENTRY, contextrecord : *mut CONTEXT, handlerdata : *mut *mut core::ffi::c_void, establisherframe : *mut u64, contextpointers : *mut KNONVOLATILE_CONTEXT_POINTERS) -> super::super::Kernel:: EXCEPTION_ROUTINE);
                    #[cfg(target_arch = "aarch64")]
                    windows_link::link!("kernel32.dll" "win64" fn RtlVirtualUnwind(handlertype : RTL_VIRTUAL_UNWIND_HANDLER_TYPE, imagebase : usize, controlpc : usize, functionentry : *const IMAGE_ARM64_RUNTIME_FUNCTION_ENTRY, contextrecord : *mut CONTEXT, handlerdata : *mut *mut core::ffi::c_void, establisherframe : *mut usize, contextpointers : *mut KNONVOLATILE_CONTEXT_POINTERS) -> super::super::Kernel:: EXCEPTION_ROUTINE);
                    #[repr(C)]
                    #[derive(Clone, Copy)]
                    pub union ARM64_NT_NEON128 {
                        pub Anonymous: ARM64_NT_NEON128_0,
                        pub D: [f64; 2],
                        pub S: [f32; 4],
                        pub H: [u16; 8],
                        pub B: [u8; 16],
                    }
                    impl Default for ARM64_NT_NEON128 {
                        fn default() -> Self {
                            unsafe { core::mem::zeroed() }
                        }
                    }
                    #[repr(C)]
                    #[derive(Clone, Copy, Default)]
                    pub struct ARM64_NT_NEON128_0 {
                        pub Low: u64,
                        pub High: i64,
                    }
                    #[repr(C)]
                    #[cfg(target_arch = "x86")]
                    #[derive(Clone, Copy)]
                    pub struct CONTEXT {
                        pub ContextFlags: CONTEXT_FLAGS,
                        pub Dr0: u32,
                        pub Dr1: u32,
                        pub Dr2: u32,
                        pub Dr3: u32,
                        pub Dr6: u32,
                        pub Dr7: u32,
                        pub FloatSave: super::super::Kernel::FLOATING_SAVE_AREA,
                        pub SegGs: u32,
                        pub SegFs: u32,
                        pub SegEs: u32,
                        pub SegDs: u32,
                        pub Edi: u32,
                        pub Esi: u32,
                        pub Ebx: u32,
                        pub Edx: u32,
                        pub Ecx: u32,
                        pub Eax: u32,
                        pub Ebp: u32,
                        pub Eip: u32,
                        pub SegCs: u32,
                        pub EFlags: u32,
                        pub Esp: u32,
                        pub SegSs: u32,
                        pub ExtendedRegisters: [u8; 512],
                    }
                    #[cfg(target_arch = "x86")]
                    impl Default for CONTEXT {
                        fn default() -> Self {
                            unsafe { core::mem::zeroed() }
                        }
                    }
                    #[repr(C)]
                    #[cfg(any(target_arch = "arm64ec", target_arch = "x86_64"))]
                    #[derive(Clone, Copy)]
                    pub struct CONTEXT {
                        pub P1Home: u64,
                        pub P2Home: u64,
                        pub P3Home: u64,
                        pub P4Home: u64,
                        pub P5Home: u64,
                        pub P6Home: u64,
                        pub ContextFlags: CONTEXT_FLAGS,
                        pub MxCsr: u32,
                        pub SegCs: u16,
                        pub SegDs: u16,
                        pub SegEs: u16,
                        pub SegFs: u16,
                        pub SegGs: u16,
                        pub SegSs: u16,
                        pub EFlags: u32,
                        pub Dr0: u64,
                        pub Dr1: u64,
                        pub Dr2: u64,
                        pub Dr3: u64,
                        pub Dr6: u64,
                        pub Dr7: u64,
                        pub Rax: u64,
                        pub Rcx: u64,
                        pub Rdx: u64,
                        pub Rbx: u64,
                        pub Rsp: u64,
                        pub Rbp: u64,
                        pub Rsi: u64,
                        pub Rdi: u64,
                        pub R8: u64,
                        pub R9: u64,
                        pub R10: u64,
                        pub R11: u64,
                        pub R12: u64,
                        pub R13: u64,
                        pub R14: u64,
                        pub R15: u64,
                        pub Rip: u64,
                        pub Anonymous: CONTEXT_0,
                        pub VectorRegister: [M128A; 26],
                        pub VectorControl: u64,
                        pub DebugControl: u64,
                        pub LastBranchToRip: u64,
                        pub LastBranchFromRip: u64,
                        pub LastExceptionToRip: u64,
                        pub LastExceptionFromRip: u64,
                    }
                    #[cfg(any(target_arch = "arm64ec", target_arch = "x86_64"))]
                    impl Default for CONTEXT {
                        fn default() -> Self {
                            unsafe { core::mem::zeroed() }
                        }
                    }
                    #[repr(C)]
                    #[cfg(any(target_arch = "arm64ec", target_arch = "x86_64"))]
                    #[derive(Clone, Copy)]
                    pub union CONTEXT_0 {
                        pub FltSave: XSAVE_FORMAT,
                        pub Anonymous: CONTEXT_0_0,
                    }
                    #[cfg(any(target_arch = "arm64ec", target_arch = "x86_64"))]
                    impl Default for CONTEXT_0 {
                        fn default() -> Self {
                            unsafe { core::mem::zeroed() }
                        }
                    }
                    #[repr(C)]
                    #[cfg(any(target_arch = "arm64ec", target_arch = "x86_64"))]
                    #[derive(Clone, Copy)]
                    pub struct CONTEXT_0_0 {
                        pub Header: [M128A; 2],
                        pub Legacy: [M128A; 8],
                        pub Xmm0: M128A,
                        pub Xmm1: M128A,
                        pub Xmm2: M128A,
                        pub Xmm3: M128A,
                        pub Xmm4: M128A,
                        pub Xmm5: M128A,
                        pub Xmm6: M128A,
                        pub Xmm7: M128A,
                        pub Xmm8: M128A,
                        pub Xmm9: M128A,
                        pub Xmm10: M128A,
                        pub Xmm11: M128A,
                        pub Xmm12: M128A,
                        pub Xmm13: M128A,
                        pub Xmm14: M128A,
                        pub Xmm15: M128A,
                    }
                    #[cfg(any(target_arch = "arm64ec", target_arch = "x86_64"))]
                    impl Default for CONTEXT_0_0 {
                        fn default() -> Self {
                            unsafe { core::mem::zeroed() }
                        }
                    }
                    #[repr(C)]
                    #[cfg(target_arch = "aarch64")]
                    #[derive(Clone, Copy)]
                    pub struct CONTEXT {
                        pub ContextFlags: CONTEXT_FLAGS,
                        pub Cpsr: u32,
                        pub Anonymous: CONTEXT_0,
                        pub Sp: u64,
                        pub Pc: u64,
                        pub V: [ARM64_NT_NEON128; 32],
                        pub Fpcr: u32,
                        pub Fpsr: u32,
                        pub Bcr: [u32; 8],
                        pub Bvr: [u64; 8],
                        pub Wcr: [u32; 2],
                        pub Wvr: [u64; 2],
                    }
                    #[cfg(target_arch = "aarch64")]
                    impl Default for CONTEXT {
                        fn default() -> Self {
                            unsafe { core::mem::zeroed() }
                        }
                    }
                    #[repr(C)]
                    #[cfg(target_arch = "aarch64")]
                    #[derive(Clone, Copy)]
                    pub union CONTEXT_0 {
                        pub Anonymous: CONTEXT_0_0,
                        pub X: [u64; 31],
                    }
                    #[cfg(target_arch = "aarch64")]
                    impl Default for CONTEXT_0 {
                        fn default() -> Self {
                            unsafe { core::mem::zeroed() }
                        }
                    }
                    #[repr(C)]
                    #[cfg(target_arch = "aarch64")]
                    #[derive(Clone, Copy, Default)]
                    pub struct CONTEXT_0_0 {
                        pub X0: u64,
                        pub X1: u64,
                        pub X2: u64,
                        pub X3: u64,
                        pub X4: u64,
                        pub X5: u64,
                        pub X6: u64,
                        pub X7: u64,
                        pub X8: u64,
                        pub X9: u64,
                        pub X10: u64,
                        pub X11: u64,
                        pub X12: u64,
                        pub X13: u64,
                        pub X14: u64,
                        pub X15: u64,
                        pub X16: u64,
                        pub X17: u64,
                        pub X18: u64,
                        pub X19: u64,
                        pub X20: u64,
                        pub X21: u64,
                        pub X22: u64,
                        pub X23: u64,
                        pub X24: u64,
                        pub X25: u64,
                        pub X26: u64,
                        pub X27: u64,
                        pub X28: u64,
                        pub Fp: u64,
                        pub Lr: u64,
                    }
                    pub type CONTEXT_FLAGS = u32;
                    pub const EXCEPTION_CONTINUE_EXECUTION: i32 = -1i32;
                    pub const EXCEPTION_CONTINUE_SEARCH: i32 = 0i32;
                    #[repr(C)]
                    #[derive(Clone, Copy)]
                    pub struct EXCEPTION_POINTERS {
                        pub ExceptionRecord: *mut EXCEPTION_RECORD,
                        pub ContextRecord: *mut CONTEXT,
                    }
                    impl Default for EXCEPTION_POINTERS {
                        fn default() -> Self {
                            unsafe { core::mem::zeroed() }
                        }
                    }
                    #[repr(C)]
                    #[derive(Clone, Copy)]
                    pub struct EXCEPTION_RECORD {
                        pub ExceptionCode: super::super::super::Foundation::NTSTATUS,
                        pub ExceptionFlags: u32,
                        pub ExceptionRecord: *mut EXCEPTION_RECORD,
                        pub ExceptionAddress: *mut core::ffi::c_void,
                        pub NumberParameters: u32,
                        pub ExceptionInformation: [usize; 15],
                    }
                    impl Default for EXCEPTION_RECORD {
                        fn default() -> Self {
                            unsafe { core::mem::zeroed() }
                        }
                    }
                    #[repr(C)]
                    #[derive(Clone, Copy)]
                    pub struct IMAGE_ARM64_RUNTIME_FUNCTION_ENTRY {
                        pub BeginAddress: u32,
                        pub Anonymous: IMAGE_ARM64_RUNTIME_FUNCTION_ENTRY_0,
                    }
                    impl Default for IMAGE_ARM64_RUNTIME_FUNCTION_ENTRY {
                        fn default() -> Self {
                            unsafe { core::mem::zeroed() }
                        }
                    }
                    #[repr(C)]
                    #[derive(Clone, Copy)]
                    pub union IMAGE_ARM64_RUNTIME_FUNCTION_ENTRY_0 {
                        pub UnwindData: u32,
                        pub Anonymous: IMAGE_ARM64_RUNTIME_FUNCTION_ENTRY_0_0,
                    }
                    impl Default for IMAGE_ARM64_RUNTIME_FUNCTION_ENTRY_0 {
                        fn default() -> Self {
                            unsafe { core::mem::zeroed() }
                        }
                    }
                    #[repr(C)]
                    #[derive(Clone, Copy, Default)]
                    pub struct IMAGE_ARM64_RUNTIME_FUNCTION_ENTRY_0_0 {
                        pub _bitfield: u32,
                    }
                    #[repr(C)]
                    #[derive(Clone, Copy)]
                    pub struct IMAGE_RUNTIME_FUNCTION_ENTRY {
                        pub BeginAddress: u32,
                        pub EndAddress: u32,
                        pub Anonymous: IMAGE_RUNTIME_FUNCTION_ENTRY_0,
                    }
                    impl Default for IMAGE_RUNTIME_FUNCTION_ENTRY {
                        fn default() -> Self {
                            unsafe { core::mem::zeroed() }
                        }
                    }
                    #[repr(C)]
                    #[derive(Clone, Copy)]
                    pub union IMAGE_RUNTIME_FUNCTION_ENTRY_0 {
                        pub UnwindInfoAddress: u32,
                        pub UnwindData: u32,
                    }
                    impl Default for IMAGE_RUNTIME_FUNCTION_ENTRY_0 {
                        fn default() -> Self {
                            unsafe { core::mem::zeroed() }
                        }
                    }
                    #[repr(C)]
                    #[cfg(target_arch = "x86")]
                    #[derive(Clone, Copy, Default)]
                    pub struct KNONVOLATILE_CONTEXT_POINTERS {
                        pub Dummy: u32,
                    }
                    #[repr(C)]
                    #[cfg(any(target_arch = "arm64ec", target_arch = "x86_64"))]
                    #[derive(Clone, Copy)]
                    pub struct KNONVOLATILE_CONTEXT_POINTERS {
                        pub Anonymous1: KNONVOLATILE_CONTEXT_POINTERS_0,
                        pub Anonymous2: KNONVOLATILE_CONTEXT_POINTERS_1,
                    }
                    #[cfg(any(target_arch = "arm64ec", target_arch = "x86_64"))]
                    impl Default for KNONVOLATILE_CONTEXT_POINTERS {
                        fn default() -> Self {
                            unsafe { core::mem::zeroed() }
                        }
                    }
                    #[repr(C)]
                    #[cfg(any(target_arch = "arm64ec", target_arch = "x86_64"))]
                    #[derive(Clone, Copy)]
                    pub union KNONVOLATILE_CONTEXT_POINTERS_0 {
                        pub FloatingContext: [*mut M128A; 16],
                        pub Anonymous: KNONVOLATILE_CONTEXT_POINTERS_0_0,
                    }
                    #[cfg(any(target_arch = "arm64ec", target_arch = "x86_64"))]
                    impl Default for KNONVOLATILE_CONTEXT_POINTERS_0 {
                        fn default() -> Self {
                            unsafe { core::mem::zeroed() }
                        }
                    }
                    #[repr(C)]
                    #[cfg(any(target_arch = "arm64ec", target_arch = "x86_64"))]
                    #[derive(Clone, Copy)]
                    pub struct KNONVOLATILE_CONTEXT_POINTERS_0_0 {
                        pub Xmm0: *mut M128A,
                        pub Xmm1: *mut M128A,
                        pub Xmm2: *mut M128A,
                        pub Xmm3: *mut M128A,
                        pub Xmm4: *mut M128A,
                        pub Xmm5: *mut M128A,
                        pub Xmm6: *mut M128A,
                        pub Xmm7: *mut M128A,
                        pub Xmm8: *mut M128A,
                        pub Xmm9: *mut M128A,
                        pub Xmm10: *mut M128A,
                        pub Xmm11: *mut M128A,
                        pub Xmm12: *mut M128A,
                        pub Xmm13: *mut M128A,
                        pub Xmm14: *mut M128A,
                        pub Xmm15: *mut M128A,
                    }
                    #[cfg(any(target_arch = "arm64ec", target_arch = "x86_64"))]
                    impl Default for KNONVOLATILE_CONTEXT_POINTERS_0_0 {
                        fn default() -> Self {
                            unsafe { core::mem::zeroed() }
                        }
                    }
                    #[repr(C)]
                    #[cfg(any(target_arch = "arm64ec", target_arch = "x86_64"))]
                    #[derive(Clone, Copy)]
                    pub union KNONVOLATILE_CONTEXT_POINTERS_1 {
                        pub IntegerContext: [*mut u64; 16],
                        pub Anonymous: KNONVOLATILE_CONTEXT_POINTERS_1_0,
                    }
                    #[cfg(any(target_arch = "arm64ec", target_arch = "x86_64"))]
                    impl Default for KNONVOLATILE_CONTEXT_POINTERS_1 {
                        fn default() -> Self {
                            unsafe { core::mem::zeroed() }
                        }
                    }
                    #[repr(C)]
                    #[cfg(any(target_arch = "arm64ec", target_arch = "x86_64"))]
                    #[derive(Clone, Copy)]
                    pub struct KNONVOLATILE_CONTEXT_POINTERS_1_0 {
                        pub Rax: *mut u64,
                        pub Rcx: *mut u64,
                        pub Rdx: *mut u64,
                        pub Rbx: *mut u64,
                        pub Rsp: *mut u64,
                        pub Rbp: *mut u64,
                        pub Rsi: *mut u64,
                        pub Rdi: *mut u64,
                        pub R8: *mut u64,
                        pub R9: *mut u64,
                        pub R10: *mut u64,
                        pub R11: *mut u64,
                        pub R12: *mut u64,
                        pub R13: *mut u64,
                        pub R14: *mut u64,
                        pub R15: *mut u64,
                    }
                    #[cfg(any(target_arch = "arm64ec", target_arch = "x86_64"))]
                    impl Default for KNONVOLATILE_CONTEXT_POINTERS_1_0 {
                        fn default() -> Self {
                            unsafe { core::mem::zeroed() }
                        }
                    }
                    #[repr(C)]
                    #[cfg(target_arch = "aarch64")]
                    #[derive(Clone, Copy)]
                    pub struct KNONVOLATILE_CONTEXT_POINTERS {
                        pub X19: *mut u64,
                        pub X20: *mut u64,
                        pub X21: *mut u64,
                        pub X22: *mut u64,
                        pub X23: *mut u64,
                        pub X24: *mut u64,
                        pub X25: *mut u64,
                        pub X26: *mut u64,
                        pub X27: *mut u64,
                        pub X28: *mut u64,
                        pub Fp: *mut u64,
                        pub Lr: *mut u64,
                        pub D8: *mut u64,
                        pub D9: *mut u64,
                        pub D10: *mut u64,
                        pub D11: *mut u64,
                        pub D12: *mut u64,
                        pub D13: *mut u64,
                        pub D14: *mut u64,
                        pub D15: *mut u64,
                    }
                    #[cfg(target_arch = "aarch64")]
                    impl Default for KNONVOLATILE_CONTEXT_POINTERS {
                        fn default() -> Self {
                            unsafe { core::mem::zeroed() }
                        }
                    }
                    #[repr(C)]
                    #[derive(Clone, Copy, Default)]
                    pub struct M128A {
                        pub Low: u64,
                        pub High: i64,
                    }
                    pub type PVECTORED_EXCEPTION_HANDLER = Option<
                        unsafe extern "win64" fn(exceptioninfo: *mut EXCEPTION_POINTERS) -> i32,
                    >;
                    pub type RTL_VIRTUAL_UNWIND_HANDLER_TYPE = u32;
                    #[repr(C)]
                    #[cfg(any(
                        target_arch = "aarch64",
                        target_arch = "arm64ec",
                        target_arch = "x86_64"
                    ))]
                    #[derive(Clone, Copy)]
                    pub struct UNWIND_HISTORY_TABLE {
                        pub Count: u32,
                        pub LocalHint: u8,
                        pub GlobalHint: u8,
                        pub Search: u8,
                        pub Once: u8,
                        pub LowAddress: usize,
                        pub HighAddress: usize,
                        pub Entry: [UNWIND_HISTORY_TABLE_ENTRY; 12],
                    }
                    #[cfg(any(
                        target_arch = "aarch64",
                        target_arch = "arm64ec",
                        target_arch = "x86_64"
                    ))]
                    impl Default for UNWIND_HISTORY_TABLE {
                        fn default() -> Self {
                            unsafe { core::mem::zeroed() }
                        }
                    }
                    #[repr(C)]
                    #[cfg(any(target_arch = "arm64ec", target_arch = "x86_64"))]
                    #[derive(Clone, Copy)]
                    pub struct UNWIND_HISTORY_TABLE_ENTRY {
                        pub ImageBase: usize,
                        pub FunctionEntry: *mut IMAGE_RUNTIME_FUNCTION_ENTRY,
                    }
                    #[cfg(any(target_arch = "arm64ec", target_arch = "x86_64"))]
                    impl Default for UNWIND_HISTORY_TABLE_ENTRY {
                        fn default() -> Self {
                            unsafe { core::mem::zeroed() }
                        }
                    }
                    #[repr(C)]
                    #[cfg(target_arch = "aarch64")]
                    #[derive(Clone, Copy)]
                    pub struct UNWIND_HISTORY_TABLE_ENTRY {
                        pub ImageBase: usize,
                        pub FunctionEntry: *mut IMAGE_ARM64_RUNTIME_FUNCTION_ENTRY,
                    }
                    #[cfg(target_arch = "aarch64")]
                    impl Default for UNWIND_HISTORY_TABLE_ENTRY {
                        fn default() -> Self {
                            unsafe { core::mem::zeroed() }
                        }
                    }
                    pub const UNW_FLAG_NHANDLER: RTL_VIRTUAL_UNWIND_HANDLER_TYPE = 0u32;
                    #[repr(C)]
                    #[cfg(target_arch = "x86")]
                    #[derive(Clone, Copy)]
                    pub struct XSAVE_FORMAT {
                        pub ControlWord: u16,
                        pub StatusWord: u16,
                        pub TagWord: u8,
                        pub Reserved1: u8,
                        pub ErrorOpcode: u16,
                        pub ErrorOffset: u32,
                        pub ErrorSelector: u16,
                        pub Reserved2: u16,
                        pub DataOffset: u32,
                        pub DataSelector: u16,
                        pub Reserved3: u16,
                        pub MxCsr: u32,
                        pub MxCsr_Mask: u32,
                        pub FloatRegisters: [M128A; 8],
                        pub XmmRegisters: [M128A; 8],
                        pub Reserved4: [u8; 224],
                    }
                    #[cfg(target_arch = "x86")]
                    impl Default for XSAVE_FORMAT {
                        fn default() -> Self {
                            unsafe { core::mem::zeroed() }
                        }
                    }
                    #[repr(C)]
                    #[cfg(any(
                        target_arch = "aarch64",
                        target_arch = "arm64ec",
                        target_arch = "x86_64"
                    ))]
                    #[derive(Clone, Copy)]
                    pub struct XSAVE_FORMAT {
                        pub ControlWord: u16,
                        pub StatusWord: u16,
                        pub TagWord: u8,
                        pub Reserved1: u8,
                        pub ErrorOpcode: u16,
                        pub ErrorOffset: u32,
                        pub ErrorSelector: u16,
                        pub Reserved2: u16,
                        pub DataOffset: u32,
                        pub DataSelector: u16,
                        pub Reserved3: u16,
                        pub MxCsr: u32,
                        pub MxCsr_Mask: u32,
                        pub FloatRegisters: [M128A; 8],
                        pub XmmRegisters: [M128A; 16],
                        pub Reserved4: [u8; 96],
                    }
                    #[cfg(any(
                        target_arch = "aarch64",
                        target_arch = "arm64ec",
                        target_arch = "x86_64"
                    ))]
                    impl Default for XSAVE_FORMAT {
                        fn default() -> Self {
                            unsafe { core::mem::zeroed() }
                        }
                    }
                }
                pub mod ToolHelp {
                    windows_link::link!("kernel32.dll" "win64" fn CreateToolhelp32Snapshot(dwflags : CREATE_TOOLHELP_SNAPSHOT_FLAGS, th32processid : u32) -> super::super::super::Foundation:: HANDLE);
                    windows_link::link!("kernel32.dll" "win64" fn Thread32First(hsnapshot : super::super::super::Foundation:: HANDLE, lpte : *mut THREADENTRY32) -> windows_sys::core::BOOL);
                    windows_link::link!("kernel32.dll" "win64" fn Thread32Next(hsnapshot : super::super::super::Foundation:: HANDLE, lpte : *mut THREADENTRY32) -> windows_sys::core::BOOL);
                    pub type CREATE_TOOLHELP_SNAPSHOT_FLAGS = u32;
                    pub const TH32CS_SNAPTHREAD: CREATE_TOOLHELP_SNAPSHOT_FLAGS = 4u32;
                    #[repr(C)]
                    #[derive(Clone, Copy, Default)]
                    pub struct THREADENTRY32 {
                        pub dwSize: u32,
                        pub cntUsage: u32,
                        pub th32ThreadID: u32,
                        pub th32OwnerProcessID: u32,
                        pub tpBasePri: i32,
                        pub tpDeltaPri: i32,
                        pub dwFlags: u32,
                    }
                }
            }
            pub mod Kernel {
                pub type EXCEPTION_DISPOSITION = i32;
                pub type EXCEPTION_ROUTINE = Option<
                    unsafe extern "win64" fn(
                        exceptionrecord: *mut super::Diagnostics::Debug::EXCEPTION_RECORD,
                        establisherframe: *const core::ffi::c_void,
                        contextrecord: *mut super::Diagnostics::Debug::CONTEXT,
                        dispatchercontext: *const core::ffi::c_void,
                    ) -> EXCEPTION_DISPOSITION,
                >;
                #[repr(C)]
                #[cfg(target_arch = "x86")]
                #[derive(Clone, Copy)]
                pub struct FLOATING_SAVE_AREA {
                    pub ControlWord: u32,
                    pub StatusWord: u32,
                    pub TagWord: u32,
                    pub ErrorOffset: u32,
                    pub ErrorSelector: u32,
                    pub DataOffset: u32,
                    pub DataSelector: u32,
                    pub RegisterArea: [u8; 80],
                    pub Spare0: u32,
                }
                #[cfg(target_arch = "x86")]
                impl Default for FLOATING_SAVE_AREA {
                    fn default() -> Self {
                        unsafe { core::mem::zeroed() }
                    }
                }
                #[repr(C)]
                #[cfg(any(
                    target_arch = "aarch64",
                    target_arch = "arm64ec",
                    target_arch = "x86_64"
                ))]
                #[derive(Clone, Copy)]
                pub struct FLOATING_SAVE_AREA {
                    pub ControlWord: u32,
                    pub StatusWord: u32,
                    pub TagWord: u32,
                    pub ErrorOffset: u32,
                    pub ErrorSelector: u32,
                    pub DataOffset: u32,
                    pub DataSelector: u32,
                    pub RegisterArea: [u8; 80],
                    pub Cr0NpxState: u32,
                }
                #[cfg(any(
                    target_arch = "aarch64",
                    target_arch = "arm64ec",
                    target_arch = "x86_64"
                ))]
                impl Default for FLOATING_SAVE_AREA {
                    fn default() -> Self {
                        unsafe { core::mem::zeroed() }
                    }
                }
            }
            pub mod LibraryLoader {
                windows_link::link!("kernel32.dll" "win64" fn GetModuleFileNameW(hmodule : super::super::Foundation:: HMODULE, lpfilename : windows_sys::core::PWSTR, nsize : u32) -> u32);
                windows_link::link!("kernel32.dll" "win64" fn GetModuleHandleA(lpmodulename : windows_sys::core::PCSTR) -> super::super::Foundation:: HMODULE);
                windows_link::link!("kernel32.dll" "win64" fn GetModuleHandleExW(dwflags : u32, lpmodulename : windows_sys::core::PCWSTR, phmodule : *mut super::super::Foundation:: HMODULE) -> windows_sys::core::BOOL);
                windows_link::link!("kernel32.dll" "win64" fn GetModuleHandleW(lpmodulename : windows_sys::core::PCWSTR) -> super::super::Foundation:: HMODULE);
                windows_link::link!("kernel32.dll" "win64" fn GetProcAddress(hmodule : super::super::Foundation:: HMODULE, lpprocname : windows_sys::core::PCSTR) -> super::super::Foundation:: FARPROC);
                windows_link::link!("kernel32.dll" "win64" fn LoadLibraryExW(lplibfilename : windows_sys::core::PCWSTR, hfile : super::super::Foundation:: HANDLE, dwflags : LOAD_LIBRARY_FLAGS) -> super::super::Foundation:: HMODULE);
                windows_link::link!("kernel32.dll" "win64" fn LoadLibraryW(lplibfilename : windows_sys::core::PCWSTR) -> super::super::Foundation:: HMODULE);
                pub const GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS: u32 = 4u32;
                pub const GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT: u32 = 2u32;
                pub type LOAD_LIBRARY_FLAGS = u32;
                pub const LOAD_LIBRARY_SEARCH_SYSTEM32: LOAD_LIBRARY_FLAGS = 2048u32;
                pub const LOAD_WITH_ALTERED_SEARCH_PATH: LOAD_LIBRARY_FLAGS = 8u32;
            }
            pub mod Memory {
                windows_link::link!("kernel32.dll" "win64" fn CreateFileMappingW(hfile : super::super::Foundation:: HANDLE, lpfilemappingattributes : *const super::super::Security:: SECURITY_ATTRIBUTES, flprotect : PAGE_PROTECTION_FLAGS, dwmaximumsizehigh : u32, dwmaximumsizelow : u32, lpname : windows_sys::core::PCWSTR) -> super::super::Foundation:: HANDLE);
                windows_link::link!("kernel32.dll" "win64" fn DiscardVirtualMemory(virtualaddress : *mut core::ffi::c_void, size : usize) -> u32);
                windows_link::link!("kernel32.dll" "win64" fn GetWriteWatch(dwflags : u32, lpbaseaddress : *const core::ffi::c_void, dwregionsize : usize, lpaddresses : *mut *mut core::ffi::c_void, lpdwcount : *mut usize, lpdwgranularity : *mut u32) -> u32);
                windows_link::link!("kernel32.dll" "win64" fn MapViewOfFile(hfilemappingobject : super::super::Foundation:: HANDLE, dwdesiredaccess : FILE_MAP, dwfileoffsethigh : u32, dwfileoffsetlow : u32, dwnumberofbytestomap : usize) -> MEMORY_MAPPED_VIEW_ADDRESS);
                windows_link::link!("kernel32.dll" "win64" fn UnmapViewOfFile(lpbaseaddress : MEMORY_MAPPED_VIEW_ADDRESS) -> windows_sys::core::BOOL);
                windows_link::link!("kernel32.dll" "win64" fn VirtualAlloc(lpaddress : *const core::ffi::c_void, dwsize : usize, flallocationtype : VIRTUAL_ALLOCATION_TYPE, flprotect : PAGE_PROTECTION_FLAGS) -> *mut core::ffi::c_void);
                windows_link::link!("kernel32.dll" "win64" fn VirtualFree(lpaddress : *mut core::ffi::c_void, dwsize : usize, dwfreetype : VIRTUAL_FREE_TYPE) -> windows_sys::core::BOOL);
                windows_link::link!("kernel32.dll" "win64" fn VirtualProtect(lpaddress : *const core::ffi::c_void, dwsize : usize, flnewprotect : PAGE_PROTECTION_FLAGS, lpfloldprotect : *mut PAGE_PROTECTION_FLAGS) -> windows_sys::core::BOOL);
                windows_link::link!("kernel32.dll" "win64" fn VirtualQuery(lpaddress : *const core::ffi::c_void, lpbuffer : *mut MEMORY_BASIC_INFORMATION, dwlength : usize) -> usize);
                windows_link::link!("kernel32.dll" "win64" fn VirtualUnlock(lpaddress : *const core::ffi::c_void, dwsize : usize) -> windows_sys::core::BOOL);
                pub type FILE_MAP = u32;
                pub const FILE_MAP_ALL_ACCESS: FILE_MAP = 983071u32;
                #[repr(C)]
                #[cfg(target_arch = "x86")]
                #[derive(Clone, Copy)]
                pub struct MEMORY_BASIC_INFORMATION {
                    pub BaseAddress: *mut core::ffi::c_void,
                    pub AllocationBase: *mut core::ffi::c_void,
                    pub AllocationProtect: PAGE_PROTECTION_FLAGS,
                    pub RegionSize: usize,
                    pub State: VIRTUAL_ALLOCATION_TYPE,
                    pub Protect: PAGE_PROTECTION_FLAGS,
                    pub Type: PAGE_TYPE,
                }
                #[cfg(target_arch = "x86")]
                impl Default for MEMORY_BASIC_INFORMATION {
                    fn default() -> Self {
                        unsafe { core::mem::zeroed() }
                    }
                }
                #[repr(C)]
                #[cfg(any(
                    target_arch = "aarch64",
                    target_arch = "arm64ec",
                    target_arch = "x86_64"
                ))]
                #[derive(Clone, Copy)]
                pub struct MEMORY_BASIC_INFORMATION {
                    pub BaseAddress: *mut core::ffi::c_void,
                    pub AllocationBase: *mut core::ffi::c_void,
                    pub AllocationProtect: PAGE_PROTECTION_FLAGS,
                    pub PartitionId: u16,
                    pub RegionSize: usize,
                    pub State: VIRTUAL_ALLOCATION_TYPE,
                    pub Protect: PAGE_PROTECTION_FLAGS,
                    pub Type: PAGE_TYPE,
                }
                #[cfg(any(
                    target_arch = "aarch64",
                    target_arch = "arm64ec",
                    target_arch = "x86_64"
                ))]
                impl Default for MEMORY_BASIC_INFORMATION {
                    fn default() -> Self {
                        unsafe { core::mem::zeroed() }
                    }
                }
                pub type MEMORY_MAPPED_VIEW_ADDRESS = *mut core::ffi::c_void;
                pub const MEM_COMMIT: VIRTUAL_ALLOCATION_TYPE = 4096u32;
                pub const MEM_DECOMMIT: VIRTUAL_FREE_TYPE = 16384u32;
                pub const MEM_FREE: VIRTUAL_ALLOCATION_TYPE = 65536u32;
                pub const MEM_IMAGE: PAGE_TYPE = 16777216u32;
                pub const MEM_MAPPED: PAGE_TYPE = 262144u32;
                pub const MEM_RELEASE: VIRTUAL_FREE_TYPE = 32768u32;
                pub const MEM_RESERVE: VIRTUAL_ALLOCATION_TYPE = 8192u32;
                pub const MEM_RESET: VIRTUAL_ALLOCATION_TYPE = 524288u32;
                pub const PAGE_EXECUTE_READ: PAGE_PROTECTION_FLAGS = 32u32;
                pub const PAGE_EXECUTE_READWRITE: PAGE_PROTECTION_FLAGS = 64u32;
                pub const PAGE_GUARD: PAGE_PROTECTION_FLAGS = 256u32;
                pub const PAGE_NOACCESS: PAGE_PROTECTION_FLAGS = 1u32;
                pub type PAGE_PROTECTION_FLAGS = u32;
                pub const PAGE_READONLY: PAGE_PROTECTION_FLAGS = 2u32;
                pub const PAGE_READWRITE: PAGE_PROTECTION_FLAGS = 4u32;
                pub type PAGE_TYPE = u32;
                pub const PAGE_WRITECOMBINE: PAGE_PROTECTION_FLAGS = 1024u32;
                pub type VIRTUAL_ALLOCATION_TYPE = u32;
                pub type VIRTUAL_FREE_TYPE = u32;
            }
            pub mod Performance {
                windows_link::link!("kernel32.dll" "win64" fn QueryPerformanceCounter(lpperformancecount : *mut i64) -> windows_sys::core::BOOL);
            }
            pub mod ProcessStatus {
                windows_link::link!("kernel32.dll" "win64" fn K32GetMappedFileNameW(hprocess : super::super::Foundation:: HANDLE, lpv : *const core::ffi::c_void, lpfilename : windows_sys::core::PWSTR, nsize : u32) -> u32);
                windows_link::link!("kernel32.dll" "win64" fn K32GetModuleInformation(hprocess : super::super::Foundation:: HANDLE, hmodule : super::super::Foundation:: HMODULE, lpmodinfo : *mut MODULEINFO, cb : u32) -> windows_sys::core::BOOL);
                windows_link::link!("kernel32.dll" "win64" fn K32GetProcessMemoryInfo(process : super::super::Foundation:: HANDLE, ppsmemcounters : *mut PROCESS_MEMORY_COUNTERS, cb : u32) -> windows_sys::core::BOOL);
                windows_link::link!("kernel32.dll" "win64" fn K32QueryWorkingSetEx(hprocess : super::super::Foundation:: HANDLE, pv : *mut core::ffi::c_void, cb : u32) -> windows_sys::core::BOOL);
                #[repr(C)]
                #[derive(Clone, Copy)]
                pub struct MODULEINFO {
                    pub lpBaseOfDll: *mut core::ffi::c_void,
                    pub SizeOfImage: u32,
                    pub EntryPoint: *mut core::ffi::c_void,
                }
                impl Default for MODULEINFO {
                    fn default() -> Self {
                        unsafe { core::mem::zeroed() }
                    }
                }
                #[repr(C)]
                #[derive(Clone, Copy, Default)]
                pub struct PROCESS_MEMORY_COUNTERS {
                    pub cb: u32,
                    pub PageFaultCount: u32,
                    pub PeakWorkingSetSize: usize,
                    pub WorkingSetSize: usize,
                    pub QuotaPeakPagedPoolUsage: usize,
                    pub QuotaPagedPoolUsage: usize,
                    pub QuotaPeakNonPagedPoolUsage: usize,
                    pub QuotaNonPagedPoolUsage: usize,
                    pub PagefileUsage: usize,
                    pub PeakPagefileUsage: usize,
                }
                #[repr(C)]
                #[derive(Clone, Copy)]
                pub union PSAPI_WORKING_SET_EX_BLOCK {
                    pub Flags: usize,
                    pub Anonymous: PSAPI_WORKING_SET_EX_BLOCK_0,
                }
                impl Default for PSAPI_WORKING_SET_EX_BLOCK {
                    fn default() -> Self {
                        unsafe { core::mem::zeroed() }
                    }
                }
                #[repr(C)]
                #[derive(Clone, Copy)]
                pub union PSAPI_WORKING_SET_EX_BLOCK_0 {
                    pub Anonymous: PSAPI_WORKING_SET_EX_BLOCK_0_0,
                    pub Invalid: PSAPI_WORKING_SET_EX_BLOCK_0_1,
                }
                impl Default for PSAPI_WORKING_SET_EX_BLOCK_0 {
                    fn default() -> Self {
                        unsafe { core::mem::zeroed() }
                    }
                }
                #[repr(C)]
                #[derive(Clone, Copy, Default)]
                pub struct PSAPI_WORKING_SET_EX_BLOCK_0_0 {
                    pub _bitfield: usize,
                }
                #[repr(C)]
                #[derive(Clone, Copy, Default)]
                pub struct PSAPI_WORKING_SET_EX_BLOCK_0_1 {
                    pub _bitfield: usize,
                }
                #[repr(C)]
                #[derive(Clone, Copy)]
                pub struct PSAPI_WORKING_SET_EX_INFORMATION {
                    pub VirtualAddress: *mut core::ffi::c_void,
                    pub VirtualAttributes: PSAPI_WORKING_SET_EX_BLOCK,
                }
                impl Default for PSAPI_WORKING_SET_EX_INFORMATION {
                    fn default() -> Self {
                        unsafe { core::mem::zeroed() }
                    }
                }
            }
            pub mod Registry {
                windows_link::link!("advapi32.dll" "win64" fn RegGetValueW(hkey : HKEY, lpsubkey : windows_sys::core::PCWSTR, lpvalue : windows_sys::core::PCWSTR, dwflags : REG_ROUTINE_FLAGS, pdwtype : *mut REG_VALUE_TYPE, pvdata : *mut core::ffi::c_void, pcbdata : *mut u32) -> super::super::Foundation:: WIN32_ERROR);
                pub type HKEY = *mut core::ffi::c_void;
                pub const HKEY_LOCAL_MACHINE: HKEY = -2147483646i32 as _;
                pub type REG_ROUTINE_FLAGS = u32;
                pub type REG_VALUE_TYPE = u32;
                pub const RRF_RT_REG_SZ: REG_ROUTINE_FLAGS = 2u32;
            }
            pub mod SystemInformation {
                windows_link::link!("kernel32.dll" "win64" fn GetLocalTime(lpsystemtime : *mut super::super::Foundation:: SYSTEMTIME));
                windows_link::link!("kernel32.dll" "win64" fn GetSystemInfo(lpsysteminfo : *mut SYSTEM_INFO));
                windows_link::link!("kernel32.dll" "win64" fn GlobalMemoryStatusEx(lpbuffer : *mut MEMORYSTATUSEX) -> windows_sys::core::BOOL);
                #[repr(C)]
                #[derive(Clone, Copy, Default)]
                pub struct MEMORYSTATUSEX {
                    pub dwLength: u32,
                    pub dwMemoryLoad: u32,
                    pub ullTotalPhys: u64,
                    pub ullAvailPhys: u64,
                    pub ullTotalPageFile: u64,
                    pub ullAvailPageFile: u64,
                    pub ullTotalVirtual: u64,
                    pub ullAvailVirtual: u64,
                    pub ullAvailExtendedVirtual: u64,
                }
                pub type PROCESSOR_ARCHITECTURE = u16;
                #[repr(C)]
                #[derive(Clone, Copy)]
                pub struct SYSTEM_INFO {
                    pub Anonymous: SYSTEM_INFO_0,
                    pub dwPageSize: u32,
                    pub lpMinimumApplicationAddress: *mut core::ffi::c_void,
                    pub lpMaximumApplicationAddress: *mut core::ffi::c_void,
                    pub dwActiveProcessorMask: usize,
                    pub dwNumberOfProcessors: u32,
                    pub dwProcessorType: u32,
                    pub dwAllocationGranularity: u32,
                    pub wProcessorLevel: u16,
                    pub wProcessorRevision: u16,
                }
                impl Default for SYSTEM_INFO {
                    fn default() -> Self {
                        unsafe { core::mem::zeroed() }
                    }
                }
                #[repr(C)]
                #[derive(Clone, Copy)]
                pub union SYSTEM_INFO_0 {
                    pub dwOemId: u32,
                    pub Anonymous: SYSTEM_INFO_0_0,
                }
                impl Default for SYSTEM_INFO_0 {
                    fn default() -> Self {
                        unsafe { core::mem::zeroed() }
                    }
                }
                #[repr(C)]
                #[derive(Clone, Copy, Default)]
                pub struct SYSTEM_INFO_0_0 {
                    pub wProcessorArchitecture: PROCESSOR_ARCHITECTURE,
                    pub wReserved: u16,
                }
            }
            pub mod Threading {
                windows_link::link!("kernel32.dll" "win64" fn CreateEventW(lpeventattributes : *const super::super::Security:: SECURITY_ATTRIBUTES, bmanualreset : windows_sys::core::BOOL, binitialstate : windows_sys::core::BOOL, lpname : windows_sys::core::PCWSTR) -> super::super::Foundation:: HANDLE);
                windows_link::link!("kernel32.dll" "win64" fn GetCurrentProcess() -> super::super::Foundation:: HANDLE);
                windows_link::link!("kernel32.dll" "win64" fn GetCurrentProcessId() -> u32);
                windows_link::link!("kernel32.dll" "win64" fn GetCurrentThread() -> super::super::Foundation:: HANDLE);
                windows_link::link!("kernel32.dll" "win64" fn GetCurrentThreadId() -> u32);
                windows_link::link!("kernel32.dll" "win64" fn GetProcessTimes(hprocess : super::super::Foundation:: HANDLE, lpcreationtime : *mut super::super::Foundation:: FILETIME, lpexittime : *mut super::super::Foundation:: FILETIME, lpkerneltime : *mut super::super::Foundation:: FILETIME, lpusertime : *mut super::super::Foundation:: FILETIME) -> windows_sys::core::BOOL);
                windows_link::link!("kernel32.dll" "win64" fn GetSystemTimes(lpidletime : *mut super::super::Foundation:: FILETIME, lpkerneltime : *mut super::super::Foundation:: FILETIME, lpusertime : *mut super::super::Foundation:: FILETIME) -> windows_sys::core::BOOL);
                windows_link::link!("kernel32.dll" "win64" fn GetThreadDescription(hthread : super::super::Foundation:: HANDLE, ppszthreaddescription : *mut windows_sys::core::PWSTR) -> windows_sys::core::HRESULT);
                windows_link::link!("kernel32.dll" "win64" fn GetThreadTimes(hthread : super::super::Foundation:: HANDLE, lpcreationtime : *mut super::super::Foundation:: FILETIME, lpexittime : *mut super::super::Foundation:: FILETIME, lpkerneltime : *mut super::super::Foundation:: FILETIME, lpusertime : *mut super::super::Foundation:: FILETIME) -> windows_sys::core::BOOL);
                windows_link::link!("kernel32.dll" "win64" fn OpenThread(dwdesiredaccess : THREAD_ACCESS_RIGHTS, binherithandle : windows_sys::core::BOOL, dwthreadid : u32) -> super::super::Foundation:: HANDLE);
                windows_link::link!("kernel32.dll" "win64" fn ResetEvent(hevent : super::super::Foundation:: HANDLE) -> windows_sys::core::BOOL);
                windows_link::link!("kernel32.dll" "win64" fn SetEvent(hevent : super::super::Foundation:: HANDLE) -> windows_sys::core::BOOL);
                windows_link::link!("kernel32.dll" "win64" fn SetThreadPriority(hthread : super::super::Foundation:: HANDLE, npriority : THREAD_PRIORITY) -> windows_sys::core::BOOL);
                windows_link::link!("kernel32.dll" "win64" fn WaitForSingleObject(hhandle : super::super::Foundation:: HANDLE, dwmilliseconds : u32) -> super::super::Foundation:: WAIT_EVENT);
                pub type THREAD_ACCESS_RIGHTS = u32;
                pub type THREAD_PRIORITY = i32;
                pub const THREAD_PRIORITY_BELOW_NORMAL: THREAD_PRIORITY = -1i32;
                pub const THREAD_PRIORITY_NORMAL: THREAD_PRIORITY = 0i32;
                pub const THREAD_QUERY_LIMITED_INFORMATION: THREAD_ACCESS_RIGHTS = 2048u32;
                pub const THREAD_SET_LIMITED_INFORMATION: THREAD_ACCESS_RIGHTS = 1024u32;
            }
        }
    }
}
