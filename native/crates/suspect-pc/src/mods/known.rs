//! The mods that know Darner's native version by the name of its library.
//!
//! JF PC Native Controls ([`ASKERS`]) asks Windows whether `darner_native.dll` is in the process. Ours is that version by another name, so without an
//! answer the mod waits for a controller library this program never asks for, and neither its keyboard and mouse nor ours reach the game. While
//! mods load, Windows tells of each library before that library's start runs. In such a mod's the import of `GetModuleHandleW` then becomes
//! [`ask`], which answers that one name with this library and leaves all others to Windows. No file is written, and no other mod is touched.
//!
//! It also turns the keyboard and mouse of the version it knows off, by Darner's names for the switches ([`SWITCHES`]): they get ours.

use std::ffi::c_void;

use windows_sys::Win32::Foundation::{HMODULE, UNICODE_STRING};
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleHandleExW, GetModuleHandleW, GetProcAddress,
};
use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};
use windows_sys::core::{PCWSTR, w};

/// The files of those mods.
const ASKERS: [&str; 1] = ["native_input.dll"];
/// What they ask for.
const THEIRS: &str = "darner_native.dll";
/// What they set, behind `DARNER_`.
const SWITCHES: [&str; 4] = ["MNK", "CONTROLS", "MAP_MOUSE", "PROMPTS"];

/// What Windows tells of a library it has loaded (`LDR_DLL_LOADED_NOTIFICATION_DATA`).
#[repr(C)]
struct Told {
    flags: u32,
    full: *const UNICODE_STRING,
    name: *const UNICODE_STRING,
    base: *mut c_void,
    size: u32,
}
const LOADED: u32 = 1;

type Tell = unsafe extern "system" fn(u32, *const Told, *mut c_void);
type Register = unsafe extern "system" fn(u32, Tell, *mut c_void, *mut *mut c_void) -> i32;
type Unregister = unsafe extern "system" fn(*mut c_void) -> i32;

/// Windows tells of the libraries it loads for as long as this is there.
pub(super) struct Listening {
    cookie: *mut c_void,
    end: Unregister,
}

impl Drop for Listening {
    fn drop(&mut self) {
        // SAFETY: what the same library gave for the beginning.
        unsafe { (self.end)(self.cookie) };
    }
}

/// Begins, for while the mods load.
pub(super) fn listen() -> Option<Listening> {
    let mut cookie = std::ptr::null_mut();
    // SAFETY: two functions of Windows' (since Vista) of just these types; `tell` stays as long as this library.
    unsafe {
        let windows = GetModuleHandleW(w!("ntdll.dll"));
        let begin: Register = std::mem::transmute(GetProcAddress(windows, c"LdrRegisterDllNotification".as_ptr().cast())?);
        let end: Unregister = std::mem::transmute(GetProcAddress(windows, c"LdrUnregisterDllNotification".as_ptr().cast())?);
        (begin(0, tell, std::ptr::null_mut(), &mut cookie) == 0).then_some(Listening { cookie, end })
    }
}

/// (Under Windows' lock for its libraries: nothing is loaded and nothing waited for here.)
unsafe extern "system" fn tell(why: u32, told: *const Told, _: *mut c_void) {
    // SAFETY: Windows' own structure and strings, for the time of the call; the library is mapped, with its imports in place.
    unsafe {
        if why != LOADED {
            return;
        }
        let (name, base) = (&*(*told).name, (*told).base as usize);
        let name = std::slice::from_raw_parts(name.Buffer, usize::from(name.Length) / 2);
        if ASKERS.iter().any(|asker| same(name, asker))
            && let Some(slot) = super::file_reads::import(base, |from| from.eq_ignore_ascii_case(b"kernel32.dll") || from.starts_with(b"api-ms-win-core-libraryloader-"), b"GetModuleHandleW")
        {
            put(slot, ask as *const () as usize);
        }
    }
}

/// # Safety
/// `slot` is a word of a mapped library's.
unsafe fn put(slot: *mut usize, function: usize) {
    let mut was = 0;
    // SAFETY: the caller's word; its page is as it was afterwards.
    unsafe {
        if VirtualProtect(slot.cast(), 8, PAGE_READWRITE, &mut was) != 0 {
            slot.write_volatile(function);
            VirtualProtect(slot.cast(), 8, was, &mut was);
        }
    }
}

fn same(name: &[u16], other: &str) -> bool {
    name.len() == other.len() && name.iter().zip(other.bytes()).all(|(&a, b)| u8::try_from(a).is_ok_and(|a| a.eq_ignore_ascii_case(&b)))
}

/// In the place of such a mod's `GetModuleHandleW`.
unsafe extern "system" fn ask(name: PCWSTR) -> HMODULE {
    // SAFETY: a name that ends with a nought, as Windows' function wants it, or none; the address is this library's own.
    unsafe {
        if !name.is_null() && same(std::slice::from_raw_parts(name, (0..).take_while(|&i| *name.add(i) != 0).count()), THEIRS) {
            let mut ours = std::ptr::null_mut();
            GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, ask as *const () as PCWSTR, &mut ours);
            return ours;
        }
        GetModuleHandleW(name)
    }
}

/// Once the mods are loaded, one of [`ASKERS`] among them (`dll`): what it set for Darner counts for this program.
pub(super) fn loaded(dll: &std::path::Path) {
    if !dll.file_name().is_some_and(|name| ASKERS.iter().any(|asker| name.eq_ignore_ascii_case(asker))) {
        return;
    }
    let mut given = Vec::new();
    for switch in SWITCHES {
        if let Ok(value) = std::env::var(format!("DARNER_{switch}")) {
            given.push(format!("{switch}={value}"));
            // SAFETY: before the title runs, on the thread that starts it; Windows' own calls for the environment may come from any.
            unsafe { std::env::set_var(format!("SUSPECT_NATIVE_{switch}"), value) };
        }
    }
    tracing::info!("mods: {} knows this version; what it asks for the keyboard and mouse counts here: {}", dll.display(), given.join(", "));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mod_that_asks_for_darners_library_gets_ours_and_others_get_windows_answer() {
        let folder = std::env::temp_dir().join(format!("suspect-known-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // (Any library of Windows' that imports the function stands for the mod.)
        let windows = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        // SAFETY: a library Windows has loaded, whose import table is read.
        let slot = |base: HMODULE| unsafe { super::super::file_reads::import(base as usize, |from| from.starts_with(b"api-ms-win-core-libraryloader-"), b"GetModuleHandleW") };
        let wide = |path: &std::path::Path| path.to_str().unwrap().encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        // SAFETY: Windows' own libraries, by their full paths; the words read are those of their import tables.
        unsafe {
            use windows_sys::Win32::Foundation::FreeLibrary;
            use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;
            let source = ["dsound.dll", "winmm.dll", "dinput8.dll", "wer.dll"].map(|name| windows.join(name)).into_iter().find(|file| {
                let library = LoadLibraryW(wide(file).as_ptr());
                !library.is_null() && slot(library).is_some()
            });
            let source = source.expect("one of them imports it");
            let load = |name: &str| {
                let file = folder.join(name);
                std::fs::copy(&source, &file).unwrap();
                let library = LoadLibraryW(wide(&file).as_ptr());
                assert!(!library.is_null());
                (library, slot(library).unwrap().read())
            };
            let listening = listen().expect("Windows tells");
            let (theirs, asks) = load("Native_Input.dll");
            let (other, plain) = load("another.dll");
            drop(listening);
            let (late, unheard) = load("native_input.asi.dll");
            assert_eq!(asks, ask as *const () as usize, "the mod's import is ours, after Windows has put its own there");
            assert_ne!(plain, asks);
            assert_ne!(unheard, asks);
            let asks: unsafe extern "system" fn(PCWSTR) -> HMODULE = std::mem::transmute(asks);
            let mut own = std::ptr::null_mut();
            GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, listen as *const () as PCWSTR, &mut own);
            assert_eq!(asks(w!("Darner_Native.dll")), own);
            assert_eq!(asks(w!("kernel32.dll")), GetModuleHandleW(w!("kernel32.dll")));
            assert_eq!(asks(std::ptr::null()), GetModuleHandleW(std::ptr::null()));
            assert!(asks(w!("darner_native.dll2")).is_null());
            for library in [theirs, other, late] {
                FreeLibrary(library);
            }
        }
        let _ = std::fs::remove_dir_all(folder);
    }
}