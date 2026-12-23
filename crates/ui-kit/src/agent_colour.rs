use std::collections::BTreeMap;

use magic_island_domain::session::Provider;

pub type Rgb = (u8, u8, u8);

const SHADE_COUNT: usize = 4;

const fn shades(provider: Provider) -> [Rgb; SHADE_COUNT] {
    match provider {
        Provider::Claude => [
            (0xe0, 0x7a, 0x4f),
            (0xfe, 0xab, 0x8a),
            (0xae, 0x57, 0x31),
            (0xfe, 0xdf, 0xd2),
        ],
        Provider::OpenCode => [
            (0x0a, 0x84, 0xff),
            (0x78, 0xb2, 0xfe),
            (0x03, 0x5f, 0xbc),
            (0xb6, 0xd5, 0xfe),
        ],
        Provider::Codex => [
            (0xff, 0xff, 0xff),
            (0xca, 0xca, 0xcd),
            (0x9e, 0x9e, 0xa1),
            (0x77, 0x77, 0x7a),
        ],
        Provider::Antigravity => [
            (0x8c, 0x7b, 0xd1),
            (0xb3, 0xa7, 0xee),
            (0x66, 0x57, 0xa0),
            (0xd5, 0xd0, 0xf9),
        ],
        Provider::Grok => [
            (0x3f, 0xb9, 0x8f),
            (0x87, 0xdf, 0xbb),
            (0x21, 0x8e, 0x6a),
            (0xd2, 0xf8, 0xe7),
        ],
    }
}

pub fn rgb(provider: Provider) -> Rgb {
    shades(provider)[0]
}

pub fn of(provider: Provider) -> slint::Color {
    colour(rgb(provider))
}

pub fn colour((red, green, blue): Rgb) -> slint::Color {
    slint::Color::from_rgb_u8(red, green, blue)
}

#[derive(Default)]
pub struct ModelShades {
    given: BTreeMap<Provider, usize>,
}

impl ModelShades {
    pub fn take(&mut self, provider: Provider) -> Rgb {
        let given = self.given.entry(provider).or_default();
        let shade = shades(provider)[(*given).min(SHADE_COUNT - 1)];
        *given += 1;
        shade
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_agent_gives_its_own_shades_in_order_and_repeats_the_last() {
        let mut shades = ModelShades::default();
        let given = [
            Provider::Claude,
            Provider::OpenCode,
            Provider::Claude,
            Provider::Claude,
            Provider::Claude,
            Provider::Claude,
            Provider::OpenCode,
        ]
        .map(|provider| shades.take(provider));
        assert_eq!(
            given,
            [
                (0xe0, 0x7a, 0x4f),
                (0x0a, 0x84, 0xff),
                (0xfe, 0xab, 0x8a),
                (0xae, 0x57, 0x31),
                (0xfe, 0xdf, 0xd2),
                (0xfe, 0xdf, 0xd2),
                (0x78, 0xb2, 0xfe),
            ]
        );
    }
}
