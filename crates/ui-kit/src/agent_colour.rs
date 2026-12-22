use magic_island_domain::session::Provider;

pub fn rgb(provider: Provider) -> (u8, u8, u8) {
    match provider {
        Provider::Claude => (0xe0, 0x7a, 0x4f),
        Provider::OpenCode => (0x0a, 0x84, 0xff),
        Provider::Codex => (0xff, 0xff, 0xff),
        Provider::Antigravity => (0x8c, 0x7b, 0xd1),
        Provider::Grok => (0x3f, 0xb9, 0x8f),
    }
}

pub fn of(provider: Provider) -> slint::Color {
    let (red, green, blue) = rgb(provider);
    slint::Color::from_rgb_u8(red, green, blue)
}
