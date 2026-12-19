//! One locale for the window, file dialogs and background workers.
use std::fs;

use anyhow::Result;
use rust_i18n::t;

use crate::locations;

const DEFAULT: &str = "zh-CN";
const SETTING: &str = "language.txt";

// Keep the names in their own language so either one is always recognizable.
pub const LANGUAGES: [(&str, &str); 2] = [(DEFAULT, "中文"), ("en", "English")];

fn supported(tag: &str) -> Option<&'static str> {
    let language = tag.trim().split(['-', '_', '.']).next()?;
    LANGUAGES.iter().map(|&(code, _)| code).find(|code| {
        code.split_once('-')
            .map_or(*code, |(lang, _)| lang)
            .eq_ignore_ascii_case(language)
    })
}

fn select(saved: Option<&str>, mut system: impl Iterator<Item = String>) -> &'static str {
    saved
        .and_then(supported)
        .or_else(|| system.find_map(|tag| supported(&tag)))
        .unwrap_or(DEFAULT)
}

pub fn init() {
    let saved = locations::settings_dir()
        .ok()
        .and_then(|dir| fs::read_to_string(dir.join(SETTING)).ok());
    rust_i18n::set_locale(select(saved.as_deref(), sys_locale::get_locales()));
}

fn save(code: &str) -> Result<()> {
    locations::write_setting(&locations::settings_dir()?.join(SETTING), code)
}

impl crate::App {
    pub fn set_language(&mut self, ctx: &eframe::egui::Context, code: &str) {
        rust_i18n::set_locale(code);
        ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Title(
            t!("app.window").into_owned(),
        ));
        if let Err(e) = save(code) {
            self.dialog = Some(crate::Dialog::Error(
                t!("settings.store_language", error = e).into_owned(),
            ));
        }
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translated_labels_include_the_supplied_values() {
        assert_eq!(
            t!("browser.title_count", locale = "zh-CN", count = 12),
            "存档列表  ·  12"
        );
        assert_eq!(
            t!("browser.title_count", locale = "en", count = 12),
            "Saves  ·  12"
        );
        assert_eq!(
            t!("app.title", locale = "invalid"),
            t!("app.title", locale = DEFAULT)
        );
    }

    #[test]
    fn preference_precedes_supported_system_languages_with_chinese_fallback() {
        let system = || {
            ["fr-FR", "en-GB", "zh-Hans-CN"]
                .map(String::from)
                .into_iter()
        };
        assert_eq!(select(Some("zh-CN\n"), system()), "zh-CN");
        assert_eq!(select(Some("EN_us"), system()), "en");
        assert_eq!(select(Some("other"), system()), "en");
        assert_eq!(select(None, system()), "en");
        assert_eq!(
            select(None, ["zh-Hant", "en"].map(String::from).into_iter()),
            "zh-CN"
        );
        assert_eq!(select(None, std::iter::empty()), DEFAULT);
    }
}
