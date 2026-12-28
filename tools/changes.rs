// changes.py prepends the engine's Writer, Change, HISTORY and lineage.
use std::collections::BTreeMap;

fn main() {
    assert_eq!(RELEASES.last().unwrap().1, CURRENT);
    let mut previous = BTreeMap::new();
    for (index, &(version, layout)) in RELEASES.iter().enumerate() {
        let mut held = BTreeMap::new();
        let mut add = |owner: &str, name: &str, fill: &[u8]| {
            let key = format!("{owner} {name}");
            let hex: String = fill.iter().map(|b| format!("{b:02x}")).collect();
            if let Some(existing) = held.insert(key.clone(), hex.clone()) {
                assert_eq!(existing, hex, "conflicting defaults for {key}");
            }
        };
        for (writer, ancestor) in HISTORY.iter().zip(lineage(find(layout))) {
            if !ancestor {
                continue;
            }
            for change in writer.adds {
                match *change {
                    Fields(owner, names) => {
                        for name in names {
                            add(owner, name, &[]);
                        }
                    }
                    Filled(owner, name, bytes) => add(owner, name, bytes),
                    Variant(owner, name) => add(owner, &format!("@{name}"), &[]),
                    LeavesOut(owner, names) => panic!("{version} drops {owner}.{names:?}"),
                    // Handled by the wire converter.
                    Change::ManagerStores
                    | Value(_)
                    | Widened("GeneralBuildingTypes", "overlay_walls") => {}
                    Widened(owner, name) => panic!("{version} widens {owner}.{name}"),
                }
            }
        }
        for (key, value) in &previous {
            assert_eq!(held.get(key), Some(value), "{version} changed {key}");
        }
        for (key, hex) in &held {
            if index > 0 && !previous.contains_key(key) {
                let space = if hex.is_empty() { "" } else { " " };
                println!("{version} {key}{space}{hex}");
            }
        }
        previous = held;
    }
}
