//! The installation's colours: a handful of base colours per mode, from which `app.css` derives
//! every other token. Whoever hosts AIMS picks a preset and may override any colour from a JSON file.
//! A value reaches the page only if it is `#RRGGBB`; the readable text colour on top of each one is
//! computed here.

use serde_json::Value;

use crate::config::theme::ThemeSettings;

const KEYS: [&str; 8] = [
    "paper", "text", "accent", "success", "warning", "danger", "agent", "info",
];
/// Where the colours that carry text on top start in [`KEYS`]: all but the paper and the text.
const FIRST_FILL: usize = 2;
const PAPER: usize = 0;
const TEXT: usize = 1;
const ACCENT: usize = 2;
const WHITE: Colour = Colour([255, 255, 255]);
const DEFAULT_PRESET: &str = "terracota";

struct Preset {
    name: &'static str,
    light: [Colour; 8],
    dark: [Colour; 8],
}

const PRESETS: [Preset; 4] = [
    Preset {
        name: DEFAULT_PRESET,
        light: hex([
            0xFBFAF9, 0x221E1B, 0xC55026, 0x15803D, 0xA16207, 0xCE2727, 0x6D28D9, 0x0369A1,
        ]),
        dark: hex([
            0x1B1A18, 0xE9E6E2, 0xE67A4C, 0x4ADE80, 0xFBBF24, 0xF87171, 0xA78BFA, 0x38BDF8,
        ]),
    },
    Preset {
        name: "tinta",
        light: hex([
            0xF4F5F2, 0x1C2333, 0x1D2B64, 0x2E7D4F, 0xA15C07, 0xB3261E, 0x0F766E, 0x1D4ED8,
        ]),
        dark: hex([
            0x14161C, 0xE6E8EE, 0x8FA3E8, 0x6CCB91, 0xF2B35C, 0xF08A82, 0x2DD4BF, 0x93B4FF,
        ]),
    },
    Preset {
        name: "bosque",
        light: hex([
            0xF3F5F0, 0x1E2A1F, 0x2F6B3A, 0x0E7C66, 0xA16207, 0xB42318, 0x7C3AED, 0x0E6BA8,
        ]),
        dark: hex([
            0x121612, 0xE3EAE0, 0x7BC48A, 0x5EEAD4, 0xFACC15, 0xFCA5A5, 0xC4B5FD, 0x7DD3FC,
        ]),
    },
    Preset {
        name: "grafito",
        light: hex([
            0xF7F7F6, 0x1A1A1A, 0x2B2B2B, 0x1F7A4D, 0x9A6700, 0xC0362C, 0x5B4BC4, 0x1F6FB2,
        ]),
        dark: hex([
            0x17181A, 0xEDEDED, 0xE5E5E5, 0x5BD39A, 0xF5C04E, 0xFF8A80, 0xB4A9FF, 0x8CC8FF,
        ]),
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Colour([u8; 3]);

const fn hex(values: [u32; 8]) -> [Colour; 8] {
    let mut colours = [WHITE; 8];
    let mut i = 0;
    while i < 8 {
        let [_, r, g, b] = values[i].to_be_bytes();
        colours[i] = Colour([r, g, b]);
        i += 1;
    }
    colours
}

impl Colour {
    fn parse(value: &Value) -> Option<Self> {
        let digits = value.as_str()?.strip_prefix('#')?;
        if digits.len() != 6 {
            return None;
        }
        let bytes = hex::decode(digits).ok()?;
        Some(Self([bytes[0], bytes[1], bytes[2]]))
    }

    fn css(self) -> String {
        let [r, g, b] = self.0;
        format!("#{r:02X}{g:02X}{b:02X}")
    }

    /// 40% of the way to white: the dark version of a custom colour that came without one.
    fn lighter(self) -> Self {
        Self(
            self.0
                .map(|c| (f64::from(c) + (255.0 - f64::from(c)) * 0.4).round() as u8),
        )
    }

    /// WCAG relative luminance.
    fn luminance(self) -> f64 {
        let [r, g, b] = self.0.map(|c| {
            let v = f64::from(c) / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    /// WCAG contrast ratio.
    fn contrast(self, other: Self) -> f64 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
}

/// The theme as the page uses it: CSS custom properties for the `<html>` style attribute.
pub struct Theme {
    pub style: String,
    pub slides: SlideColours,
}

/// The light colours an offer's presentation is drawn with.
pub struct SlideColours {
    pub paper: String,
    pub text: String,
    pub accent: String,
    pub on_accent: String,
}

impl Theme {
    pub fn load(settings: &ThemeSettings) -> Self {
        let custom = settings
            .file
            .as_deref()
            .filter(|path| !path.is_empty())
            .and_then(read_colours);
        let [light, dark] = resolve(&settings.preset, custom.as_ref());

        Self {
            style: [style("light", &light), style("dark", &dark)].join(";"),
            slides: SlideColours {
                paper: light[PAPER].css(),
                text: light[TEXT].css(),
                accent: light[ACCENT].css(),
                on_accent: readable_on(light[ACCENT], &light).css(),
            },
        }
    }
}

fn read_colours(path: &str) -> Option<Value> {
    let colours = std::fs::read_to_string(path)
        .ok()
        .and_then(|json| serde_json::from_str(&json).ok());
    if colours.is_none() {
        tracing::warn!(file = path, "AIMS_THEME_FILE is not readable JSON, ignoring it");
    }
    colours
}

/// The light and dark colours: the file's where they are valid, the preset's elsewhere.
fn resolve(preset: &str, custom: Option<&Value>) -> [[Colour; 8]; 2] {
    let base = PRESETS.iter().find(|p| p.name == preset).unwrap_or_else(|| {
        tracing::warn!(preset, "Unknown AIMS_THEME, using terracota");
        &PRESETS[0]
    });
    let given = |mode: &str, key: &str| {
        let value = custom?.get(mode)?.get(key).filter(|value| !value.is_null())?;
        let colour = Colour::parse(value);
        if colour.is_none() {
            tracing::warn!(mode, key, "Invalid colour in AIMS_THEME_FILE, using the preset's");
        }
        Some(colour)
    };

    let mut light = base.light;
    let mut dark = base.dark;
    for (i, key) in KEYS.into_iter().enumerate() {
        let custom_light = given("light", key).flatten();
        light[i] = custom_light.unwrap_or(light[i]);
        dark[i] = match given("dark", key) {
            Some(colour) => colour.unwrap_or(dark[i]),
            None if i >= FIRST_FILL => custom_light.map_or(dark[i], Colour::lighter),
            None => dark[i],
        };
    }
    [light, dark]
}

fn style(mode: &str, colours: &[Colour; 8]) -> String {
    let base = KEYS
        .iter()
        .zip(colours)
        .map(|(key, colour)| format!("--t-{key}-{mode}:{}", colour.css()));
    let on_top = KEYS
        .iter()
        .zip(colours)
        .skip(FIRST_FILL)
        .map(|(key, colour)| format!("--t-{key}-fg-{mode}:{}", readable_on(*colour, colours).css()));

    base.chain(on_top).collect::<Vec<_>>().join(";")
}

/// White, or the darker of the palette's paper and text, whichever reads better on `fill`.
fn readable_on(fill: Colour, palette: &[Colour; 8]) -> Colour {
    let (paper, text) = (palette[PAPER], palette[TEXT]);
    let darkest = if text.luminance() < paper.luminance() {
        text
    } else {
        paper
    };
    if fill.contrast(WHITE) >= fill.contrast(darkest) {
        WHITE
    } else {
        darkest
    }
}
