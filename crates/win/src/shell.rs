use std::ffi::c_void;
use std::iter::once;
use std::path::Path;

use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND, WIN32_ERROR};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Registry::{HKEY, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

const SHELL_SUCCESS_ABOVE: isize = 32;
const CURRENT_VERSION_KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
const BUILD_VALUE: &str = "CurrentBuildNumber";
const WINDOWS_11_FIRST_BUILD: u32 = 22000;
const REGISTRY_TEXT_CAPACITY: usize = 64;

pub fn open_url(url: &str) -> Result<(), String> {
    shell_open(w!("open"), &wide(url), None)
}

pub fn reveal_file(path: &Path) -> Result<(), String> {
    let text = path
        .to_str()
        .ok_or_else(|| format!("path is not UTF-8: {}", path.display()))?;
    let arguments = wide(&format!("/select,\"{text}\""));
    shell_open(w!("open"), &wide("explorer.exe"), Some(&arguments))
}

pub fn copy_text(text: &str) -> Result<(), String> {
    let units = wide(text);
    unsafe {
        OpenClipboard(None).map_err(|error| format!("cannot open the clipboard: {error}"))?;
        let filled = fill_clipboard(&units);
        let _ = CloseClipboard();
        filled
    }
}

pub fn os_version() -> Option<String> {
    let build: u32 = registry_text(HKEY_LOCAL_MACHINE, CURRENT_VERSION_KEY, BUILD_VALUE)?
        .trim()
        .parse()
        .ok()?;
    let product = if build >= WINDOWS_11_FIRST_BUILD {
        "Windows 11"
    } else {
        "Windows 10"
    };
    Some(format!("{product} (build {build})"))
}

fn shell_open(operation: PCWSTR, file: &[u16], arguments: Option<&[u16]>) -> Result<(), String> {
    let arguments = arguments.map(|units| PCWSTR(units.as_ptr()));
    let result = unsafe {
        ShellExecuteW(
            None::<HWND>,
            operation,
            PCWSTR(file.as_ptr()),
            arguments.unwrap_or(PCWSTR::null()),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize > SHELL_SUCCESS_ABOVE {
        Ok(())
    } else {
        Err(format!(
            "the shell refused to open {}",
            String::from_utf16_lossy(file)
        ))
    }
}

unsafe fn fill_clipboard(units: &[u16]) -> Result<(), String> {
    unsafe {
        EmptyClipboard().map_err(|error| format!("cannot empty the clipboard: {error}"))?;
        let bytes = std::mem::size_of_val(units);
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes)
            .map_err(|error| format!("cannot allocate clipboard memory: {error}"))?;
        let target = GlobalLock(memory);
        if target.is_null() {
            let _ = GlobalFree(Some(memory));
            return Err("cannot lock clipboard memory".to_string());
        }
        std::ptr::copy_nonoverlapping(units.as_ptr() as *const u8, target as *mut u8, bytes);
        let _ = GlobalUnlock(memory);
        let handle = HANDLE(memory.0);
        if let Err(error) = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(handle)) {
            let _ = GlobalFree(Some(memory));
            return Err(format!("cannot set clipboard text: {error}"));
        }
        Ok(())
    }
}

fn registry_text(root: HKEY, subkey: &str, value: &str) -> Option<String> {
    let subkey = wide(subkey);
    let value = wide(value);
    let mut buffer = vec![0u16; REGISTRY_TEXT_CAPACITY];
    let mut size = (buffer.len() * std::mem::size_of::<u16>()) as u32;
    let status: WIN32_ERROR = unsafe {
        RegGetValueW(
            root,
            Some(&PCWSTR(subkey.as_ptr())),
            Some(&PCWSTR(value.as_ptr())),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr() as *mut c_void),
            Some(&mut size),
        )
    };
    if status != WIN32_ERROR(0) {
        return None;
    }
    let units = &buffer[..(size as usize / std::mem::size_of::<u16>())];
    let end = units
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(units.len());
    String::from_utf16(&units[..end]).ok()
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(once(0)).collect()
}
