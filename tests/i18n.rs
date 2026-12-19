use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use vera20k_migrate::{Version, header};

fn placeholders(text: &str) -> BTreeSet<&str> {
    text.split("%{")
        .skip(1)
        .map(|part| part.split_once('}').expect("unclosed placeholder").0)
        .collect()
}

#[test]
fn every_message_has_both_languages_and_matching_placeholders() {
    let mut keys = BTreeSet::new();
    for root in ["locales/ui", "locales/core"] {
        for file in fs::read_dir(root).unwrap() {
            let path = file.unwrap().path();
            if path.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            let catalog: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            assert_eq!(catalog["_version"], 2, "{}", path.display());
            for (key, messages) in catalog.as_object().unwrap() {
                if key == "_version" {
                    continue;
                }
                assert!(keys.insert(key.clone()), "duplicate key {key}");
                let [zh, en] = ["zh-CN", "en"].map(|locale| {
                    messages[locale]
                        .as_str()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| panic!("missing {locale} for {key}"))
                });
                assert_eq!(placeholders(zh), placeholders(en), "{key}");
            }
        }
    }
    assert!(keys.contains("app.window") && keys.contains("save.unknown_layout"));
}

#[test]
fn workers_use_the_selected_language_for_save_errors() {
    for (locale, invalid, layout) in [
        ("zh-CN", "不是 VERA 20K 存档", "未知存档布局"),
        (
            "en",
            "This file is not a VERA 20K save.",
            "Unknown save layout",
        ),
    ] {
        rust_i18n::set_locale(locale);
        std::thread::spawn(move || {
            assert_eq!(header(b"bad file").unwrap_err().to_string(), invalid);
            let error = Version::from_layout(0xabc).unwrap_err().to_string();
            for value in [
                layout,
                "0x00000ABC",
                Version::FIRST.name(),
                Version::LAST.name(),
            ] {
                assert!(error.contains(value), "{error}");
            }
            assert!(!error.contains("%{"));
        })
        .join()
        .unwrap();
    }
}
