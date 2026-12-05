use windows::Win32::Foundation::LPARAM;
use windows::Win32::Graphics::Gdi::{
    DEFAULT_CHARSET, EnumFontFamiliesExW, GetDC, LOGFONTW, ReleaseDC, TEXTMETRICW,
};

pub fn font_families() -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let logfont = LOGFONTW {
        lfCharSet: DEFAULT_CHARSET,
        ..Default::default()
    };
    let data = LPARAM((&raw mut found) as isize);
    unsafe {
        let hdc = GetDC(None);
        EnumFontFamiliesExW(hdc, &raw const logfont, Some(collect_family), data, 0);
        ReleaseDC(None, hdc);
    }
    tidy(found)
}

unsafe extern "system" fn collect_family(
    logfont: *const LOGFONTW,
    _: *const TEXTMETRICW,
    _: u32,
    data: LPARAM,
) -> i32 {
    let found = unsafe { &mut *(data.0 as *mut Vec<String>) };
    let raw_name = unsafe { &(*logfont).lfFaceName };
    found.push(face_name(raw_name));
    1
}

fn face_name(raw: &[u16; 32]) -> String {
    let end = raw.iter().position(|unit| *unit == 0).unwrap_or(raw.len());
    String::from_utf16_lossy(&raw[..end])
}

fn tidy(names: Vec<String>) -> Vec<String> {
    let mut families: Vec<String> = names
        .into_iter()
        .filter(|family| !family.starts_with('@'))
        .collect();
    families.sort_by_key(|family| family.to_lowercase());
    families.dedup_by(|later, earlier| later.eq_ignore_ascii_case(earlier));
    families
}
