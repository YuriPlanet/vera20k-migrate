use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use vera20k_migrate::{Save, Version, header, migrate, migrate_file};

// One real engine save per released layout. All twelve share compat.map.
const SAMPLES: [&str; 12] = [
    "v0.4.0",
    "main-6d6caa108",
    "main-0b918d053",
    "v0.4.3",
    "storms-272bc4f52",
    "vera-commander-7c6657113",
    "derelict-manager-stores",
    "main-a91ae1cbb3",
    "phobos-ore-spawners-0e5acfe8e",
    "phobos-timer-blink-color",
    "classified-cameos",
    "kratos-aircraft-pitch",
];

fn fixture(name: &str, kind: &str) -> Vec<u8> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/{name}.{kind}.zlib"));
    let mut bytes = Vec::new();
    ZlibDecoder::new(fs::File::open(path).unwrap())
        .read_to_end(&mut bytes)
        .unwrap();
    bytes
}

fn version(name: &str) -> Version {
    Version::all().find(|v| v.name() == name).unwrap()
}

fn same_bytes(actual: &[u8], expected: &[u8]) {
    assert_eq!(actual.len(), expected.len());
    if let Some(i) = actual.iter().zip(expected).position(|(a, b)| a != b) {
        panic!(
            "first difference at {i:#x}: got {:#04x}, expected {:#04x}",
            actual[i], expected[i]
        );
    }
}

#[test]
fn all_release_pairs_preserve_metadata_and_use_the_target_rules_policy() {
    assert_eq!(SAMPLES.len(), Version::all().len());
    let samples = SAMPLES.map(|name| fixture(name, "sav"));
    for (from, src) in Version::all().zip(&samples) {
        let h = header(src).unwrap();
        assert_eq!(h.layout, from.layout());
        for (to, target) in Version::all().zip(&samples) {
            let reference = (from != to && to.requires_rules()).then_some(target.as_slice());
            let result =
                migrate(src, to, reference).unwrap_or_else(|err| panic!("{from} -> {to}: {err:#}"));
            let mut expected = h.clone();
            expected.layout = to.layout();
            if from == to {
                same_bytes(&result.bytes, src);
            } else {
                expected.rules_hash = reference.map_or(0, |r| header(r).unwrap().rules_hash);
            }
            if from <= to {
                assert!(
                    result.omitted.is_empty(),
                    "{from} -> {to}: {:?}",
                    result.omitted
                );
            }
            assert_eq!(header(&result.bytes).unwrap(), expected, "{from} -> {to}");
        }
    }
}

#[test]
fn upgrades_match_engine_and_preserve_nonempty_fields_on_return() {
    for name in [
        "v0.4.0-alpha",
        "v0.4.0-sequence",
        "v0.4.9-units",
        "classified-cameos",
    ] {
        let original = fixture(name, "sav");
        let h = header(&original).unwrap();
        let source = Version::from_layout(h.layout).unwrap();
        let upgraded = migrate(&original, version("0.5.1"), None).unwrap();
        same_bytes(&upgraded.bytes, &fixture(name, "golden"));
        let back = migrate(&upgraded.bytes, source, Some(&original)).unwrap();
        let mut expected = original;
        if !source.requires_rules() {
            expected[h.rules_offset..h.rules_offset + 8].fill(0);
        }
        same_bytes(&back.bytes, &expected);
    }
}

#[test]
fn appended_presentation_bytes_stay_after_the_manager_tables() {
    let mut original = fixture("v0.4.0-alpha", "sav");
    let tail = b"\x00\x01\xfe\xffpresentation";
    original.extend_from_slice(tail);
    let upgraded = migrate(&original, version("0.5.1"), None).unwrap();
    let mut expected = fixture("v0.4.0-alpha", "golden");
    expected.extend_from_slice(tail);
    same_bytes(&upgraded.bytes, &expected);
    let restored = migrate(&upgraded.bytes, Version::FIRST, Some(&original)).unwrap();
    same_bytes(&restored.bytes, &original);
}

#[test]
fn moving_unit_state_to_entity_slots_and_back_preserves_capture_and_cloak() {
    let original = fixture("v0.4.9-units", "sav");
    // The six manager maps at the end of this fixture contain a capture
    // manager for entity 4 and cloak state for entity 2.
    let stores = &original[original.len() - 139..];
    assert_eq!(&stores[24..32], &4u64.to_le_bytes());
    assert_eq!(&stores[98..106], &2u64.to_le_bytes());
    let legacy = migrate(&original, version("0.4.5"), None).unwrap();
    let restored = migrate(&legacy.bytes, version("0.4.9"), None).unwrap();
    assert!(restored.bytes.ends_with(stores));

    let mut unknown_entity = original;
    let start = unknown_entity.len() - 139 + 24;
    unknown_entity[start..start + 8].copy_from_slice(&999u64.to_le_bytes());
    assert!(migrate(&unknown_entity, version("0.4.5"), None).is_err());
}

#[test]
fn downgrade_masks_only_the_flags_missing_in_the_target() {
    let latest = fixture("kratos-aircraft-pitch", "sav");
    // Stock multiplayer RulePolicy in the frozen engine worlds. Retaining
    // an unknown bit makes the older client demand a custom continuation.
    let stock = 0x1_79fb_c1ffu64;
    let commander = 1 << 33;
    let bot_economy = 1 << 34;
    assert_eq!(
        &latest[344..352],
        &(stock | commander | bot_economy).to_le_bytes()
    );
    for (target, offset, expected) in [
        ("0.4.5", 312, stock),
        ("0.4.6", 312, stock | commander),
        ("0.5.0", 344, stock | commander),
    ] {
        let result = migrate(&latest, version(target), None).unwrap();
        assert!(result.omitted.contains("RulePolicy.flags"));
        assert_eq!(
            &result.bytes[offset..offset + 8],
            &expected.to_le_bytes(),
            "{target}"
        );
    }
}

#[test]
fn early_targets_require_valid_native_reference_with_matching_map_and_layout() {
    let latest = fixture("kratos-aircraft-pitch", "sav");
    let target = Version::FIRST;
    let mut native = fixture("v0.4.0", "sav");
    let h = header(&native).unwrap();
    assert!(migrate(&latest, target, None).is_err());
    for invalid in ["v0.4.0-alpha", "main-6d6caa108"] {
        assert!(migrate(&latest, target, Some(&fixture(invalid, "sav"))).is_err());
    }
    assert!(migrate(&latest, target, Some(&native[..h.len + 16])).is_err());
    native[h.rules_offset..h.rules_offset + 8].fill(0);
    assert!(migrate(&latest, target, Some(&native)).is_err());
}

#[test]
fn corrupt_body_or_disagreeing_metadata_cannot_pass_even_same_version() {
    let bytes = fixture("v0.4.0", "sav");
    let h = header(&bytes).unwrap();
    for end in [h.len, h.len + 10, bytes.len() / 2, bytes.len() - 1] {
        assert!(migrate(&bytes[..end], Version::FIRST, None).is_err());
    }
    for at in [
        12,
        h.rules_offset - 8,
        h.rules_offset + 8,
        h.len - 5,
        h.len - 4,
    ] {
        let mut invalid = bytes.clone();
        invalid[at] ^= 1;
        assert!(
            migrate(&invalid, Version::FIRST, None).is_err(),
            "offset {at}"
        );
    }
}

#[test]
fn zlib_storage_follows_target_support_and_rejects_missing_trailer() {
    let plain = fixture("classified-cameos", "sav");
    let len = header(&plain).unwrap().len;
    let mut stored = plain[..len].to_vec();
    stored.extend_from_slice(b"VERAZL1\0");
    stored.extend_from_slice(&((plain.len() - len) as u64).to_le_bytes());
    let mut encoder = ZlibEncoder::new(stored, Compression::fast());
    encoder.write_all(&plain[len..]).unwrap();
    let mut stored = encoder.finish().unwrap();
    for (name, compressed) in [
        ("0.4.3", false),
        ("0.4.4", true),
        ("0.5.0", true),
        ("0.5.1", true),
    ] {
        let to = version(name);
        let converted = migrate(&stored, to, None).unwrap();
        assert_eq!(header(&converted.bytes).unwrap().compressed, compressed);
        if name == "0.5.0" {
            same_bytes(&stored, &converted.bytes);
        }
        let mut decoded = converted.bytes[..len].to_vec();
        if compressed {
            ZlibDecoder::new(&converted.bytes[len + 16..])
                .read_to_end(&mut decoded)
                .unwrap();
        } else {
            decoded = converted.bytes;
        }
        same_bytes(&decoded, &migrate(&plain, to, None).unwrap().bytes);
    }
    stored.pop();
    assert!(migrate(&stored, Version::LAST, None).is_err());
}

#[test]
fn file_conversion_never_replaces_existing_files_or_uses_stale_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("测试 存档.sav");
    let original = fixture("v0.4.0", "sav");
    fs::write(&path, &original).unwrap();
    let src = Save::inspect(&path).unwrap();
    let to = Version::LAST;
    let taken = src.suggested_path(to);
    fs::write(&taken, b"existing").unwrap();
    for existing in [&path, &taken] {
        assert!(migrate_file(&src, to, None, existing).is_err());
    }
    assert_eq!(fs::read(&taken).unwrap(), b"existing");
    same_bytes(&fs::read(&path).unwrap(), &original);
    let free = src.suggested_path(to);
    let report = migrate_file(&src, to, None, &free).unwrap();
    assert_eq!(report.path, free);
    let output = Save::inspect(&free).unwrap();
    assert_eq!(output.version, to);
    assert_eq!(report.size as u64, output.size);
    same_bytes(&fs::read(&path).unwrap(), &original);
    let next = src.suggested_path(to);
    let mut changed = original;
    changed[24] ^= 1;
    fs::write(&path, changed).unwrap();
    assert!(migrate_file(&src, to, None, &next).is_err());
    assert!(!next.exists());
}
