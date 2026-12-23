use laravel::config::Section;

/// The colours of this installation (`docs/theme.example.json`). Read once, at boot.
#[derive(Debug, Clone, Section)]
pub struct ThemeSettings {
    /// `terracota`, `tinta`, `bosque` or `grafito`.
    #[env("AIMS_THEME", default = "terracota")]
    pub preset: String,
    /// A JSON file outside the repository that overrides any colour of the preset.
    #[env("AIMS_THEME_FILE")]
    pub file: Option<String>,
}
