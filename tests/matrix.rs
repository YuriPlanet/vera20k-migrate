use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use vera20k_migrate::{Save, Version, header, migrate, migrate_file};

// One real engine save per released layout, all on compat.map.
const SAMPLES: [&str; 16] = [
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
    "E6BC4DF9",
    "8FD1415D",
    "BCC82534",
    "B43DEA87",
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
                let target_header = header(target).unwrap();
                expected.len =
                    target_header.len - target_header.description.len() + h.description.len();
                expected.build_version = target_header.build_version;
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
        let upgraded = migrate(&original, Version::LAST, None).unwrap();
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
    let upgraded = migrate(&original, Version::LAST, None).unwrap();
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
fn bomb_visibility_changes_both_in_tables_and_when_moving_to_entity_slots() {
    let mut old = fixture("v0.4.9-units", "sav");
    // Replace the empty bomb table with one bomb on entity 2. Keep the
    // high visibility bit and a nonempty weapon after the new field.
    let count = old.len() - 139 + 8;
    assert_eq!(&old[count..count + 8], &[0; 8]);
    old[count] = 1;
    let mut bomb = 2u64.to_le_bytes().to_vec();
    bomb.extend([0; 14]); // no planter, house 0, two frame numbers, no sound
    bomb.extend(0x8000_0000_0000_0001u64.to_le_bytes());
    let extra = 8 + bomb.len(); // offset within the table, after seen_by
    bomb.extend([1, 1, 0, 0, 0, 1]); // Some(weapon 1), death bomb
    old.splice(count + 8..count + 8, bomb);
    let mut expected = old[count..].to_vec();
    expected.splice(extra..extra, [0; 8]);

    let latest = version("0.5.2");
    let inline = migrate(&old, version("0.4.5"), None).unwrap().bytes;
    for (source, target) in [(&old, version("0.4.9")), (&inline, version("0.4.5"))] {
        let mut upgraded = migrate(source, latest, None).unwrap().bytes;
        assert!(upgraded.ends_with(&expected));
        let at = upgraded.len() - expected.len() + extra;
        upgraded[at] = 2;
        upgraded.splice(at + 8..at + 8, [2u64, 4].map(u64::to_le_bytes).concat());
        same_bytes(&migrate(&upgraded, latest, None).unwrap().bytes, &upgraded);
        let restored = migrate(&upgraded, target, None).unwrap();
        assert!(restored.omitted.contains("seen_by_extra"));
        let mut original = source.clone();
        let rules = header(source).unwrap().rules_offset;
        original[rules..rules + 8].fill(0);
        same_bytes(&restored.bytes, &original);
    }
}

#[test]
fn selection_priority_and_planning_charges_match_native_save_defaults() {
    let native = fixture("E6BC4DF9", "sav");
    let previous = fixture("kratos-aircraft-pitch", "sav");
    let latest = version("0.5.2");
    let older = version("0.5.1");
    // The two native worlds have the same state but different descriptions.
    let mut expected = native[..header(&native).unwrap().len].to_vec();
    expected[12..16].copy_from_slice(&older.layout().to_le_bytes());
    expected.extend_from_slice(&previous[header(&previous).unwrap().len..]);
    same_bytes(&migrate(&expected, latest, None).unwrap().bytes, &native);
    for (priority, charges) in [(0, [0i32, 13]), (1, [7, 13])] {
        let mut save = native.clone();
        save.splice(84368..84369, [1, priority]); // WeaponSlots.select_at_front
        save[76755] = 2; // StoredPlanningState.extra_house_charges
        save.splice(76763..76763, charges.map(i32::to_le_bytes).concat());
        same_bytes(&migrate(&save, latest, None).unwrap().bytes, &save);
        let downgraded = migrate(&save, older, None).unwrap();
        assert!(downgraded.omitted.contains("select_at_front"));
        assert!(downgraded.omitted.contains("extra_house_charges"));
        same_bytes(&downgraded.bytes, &expected);
    }
}

#[test]
fn invalid_planning_charges_fail_before_copy_or_downgrade() {
    for charges in [[-1i32, 1], [1, 0]] {
        let mut save = fixture("E6BC4DF9", "sav");
        save[76755] = 2;
        save.splice(76763..76763, charges.map(i32::to_le_bytes).concat());
        for to in [version("0.5.2"), version("0.5.1")] {
            let err = migrate(&save, to, None).err().unwrap();
            assert!(format!("{err:#}").contains("StoredPlanningState.extra_house_charges"));
        }
    }
}

fn with_command(name: &str, at: usize, tag: u32, payload: &[u8]) -> Vec<u8> {
    let mut save = fixture(name, "sav");
    let source = Version::from_layout(header(&save).unwrap().layout).unwrap();
    // Replace the fixture's queued SetGameSpeed command.
    assert_eq!(&save[at..at + 5], &[27, 0, 0, 0, 4]);
    save.splice(
        at..at + 5,
        tag.to_le_bytes().into_iter().chain(payload.iter().copied()),
    );
    same_bytes(&migrate(&save, source, None).unwrap().bytes, &save);
    save
}

#[test]
fn pending_gestures_and_extended_orders_cannot_be_silently_downgraded() {
    let older = version("0.5.1");
    let queued = |tag, payload: &[u8]| with_command("E6BC4DF9", 76564, tag, payload);
    // SelectGesture with a direct selection and two empty ID lists.
    let gesture = queued(52, &[0; 22]);
    let err = migrate(&gesture, older, None).err().unwrap();
    assert!(format!("{err:#}").contains("Command.SelectGesture"));

    let mut record = [0; 111];
    record[0] = 0x04; // SynchronizedRecord with a MegaMission
    record[7] = 0x8b; // part of the source ID, not a target kind
    assert!(migrate(&queued(45, &record), older, None).is_ok());
    // Both individual orders and shared batch templates can target a wide cell.
    for (opcode, batch, at) in [
        (0x04, 0, 23),
        (0x1e, 0, 16),
        (0x2a, 0, 16),
        (0x2c, 0, 11),
        (0x37, 0x04, 24),
        (0x37, 0x2a, 17),
    ] {
        let mut order = [0; 111];
        order[0] = opcode;
        order[11] = batch;
        order[at] = 0x8b;
        assert!(migrate(&queued(45, &order), older, None).is_err());
    }
    record[0] = 0x37; // planning batch
    record[11] = 0x84; // formation
    assert!(migrate(&queued(45, &record), older, None).is_err());
}

#[test]
fn dropships_weapons_and_replay_start_match_native_defaults_and_downgrade_cleanly() {
    let latest = version("0.5.3");
    let older = version("0.5.2");
    let mut native = fixture("8FD1415D", "sav");
    let mut previous = fixture("E6BC4DF9", "sav");
    // The same world with the new fixture's eight-byte description.
    previous[24..32].copy_from_slice(&native[24..32]);
    same_bytes(&migrate(&previous, latest, None).unwrap().bytes, &native);

    // Populate fields from the end backwards so offsets stay relative to the fixture.
    native[90811] = 3; // SavedMapMetadata.replay_start
    native.splice(90819..90819, [1, 2, 3]);
    let mut basic = vec![1, 1, 0, 0, 0]; // starting_dropships = Some(1)
    basic.push(1);
    basic.extend(1u64.to_le_bytes());
    basic.extend(3u64.to_le_bytes());
    basic.extend(b"APC");
    basic.push(1);
    basic.extend(1u64.to_le_bytes());
    basic.extend(2i32.to_le_bytes());
    native.splice(90568..90571, basic);
    for at in [85507, 85499] {
        // elite_burst_flhs, burst_flhs
        native[at] = 1;
        let mut offset = [1u64, 0].map(u64::to_le_bytes).concat();
        offset.extend([6i32, -2, 3].map(i32::to_le_bytes).concat());
        native.splice(at + 8..at + 8, offset);
    }
    let mut slots = vec![1, 1, 2, 0, 0, 0]; // MultiWeapon on, SelectCount = 2
    slots.extend(1u64.to_le_bytes());
    slots.extend(1i32.to_le_bytes()); // secondary slot
    native.splice(84457..84467, slots);
    native[485] = 1; // DropshipLoadouts.scenario.starting_dropships
    same_bytes(&migrate(&native, latest, None).unwrap().bytes, &native);
    let down = migrate(&native, older, None).unwrap();
    for field in [
        "dropship_loadouts",
        "starting_dropships",
        "allowable_units",
        "allowable_unit_maximums",
        "multi_weapon",
        "multi_weapon_select_count",
        "multi_weapon_is_secondary",
        "burst_flhs",
        "elite_burst_flhs",
        "replay_start",
    ] {
        assert!(down.omitted.contains(field), "{field}");
    }
    same_bytes(&down.bytes, &previous);
}

#[test]
fn new_module_modifiers_cannot_be_reinterpreted_on_downgrade() {
    let mut save = fixture("8FD1415D", "sav");
    // ModifierStore.modifiers with one entry, keyed by u64 and targeting a u64.
    save[77090] = 1;
    save.splice(77098..77098, [0; 49]);
    let stat = 77098 + 16;
    for (tag, name) in [(17, "PrimaryWeapon"), (24, "TurretTurnLimit")] {
        save[stat] = tag;
        same_bytes(
            &migrate(&save, version("0.5.3"), None).unwrap().bytes,
            &save,
        );
        for target in ["0.4.2", "0.5.2"] {
            let err = migrate(&save, version(target), None).err().unwrap();
            assert!(format!("{err:#}").contains(name));
        }
    }
    // The earliest releases omit the entire module state, including modifiers.
    for (target, sample) in Version::all().take(2).zip(SAMPLES) {
        let reference = fixture(sample, "sav");
        let down = migrate(&save, target, Some(&reference)).unwrap();
        assert!(down.omitted.contains("ext_modules"));
    }
    save[stat] = 16; // BuildTime predates 0.5.3.
    assert!(migrate(&save, version("0.5.2"), None).is_ok());
}

#[test]
fn pending_dropship_commands_require_a_target_that_understands_them() {
    let older = version("0.5.2");
    let queued = |tag, payload: &[u8]| with_command("8FD1415D", 76653, tag, payload);
    for (tag, opcode, name) in [(53, 0x38, "DropshipLoadout"), (54, 0x39, "DropshipDraft")] {
        let mut picks = 1u64.to_le_bytes().to_vec();
        picks.push(2);
        picks.extend(0u64.to_le_bytes()); // empty base
        let mut record = [0; 111];
        record[0] = opcode;
        record[7..9].copy_from_slice(&[1, 2]);
        for save in [queued(tag, &picks), queued(45, &record)] {
            let err = migrate(&save, older, None).err().unwrap();
            assert!(format!("{err:#}").contains(name));
        }
        record[0] = 0x04;
        record[7] = opcode; // Part of a MegaMission source ID.
        assert!(migrate(&queued(45, &record), older, None).is_ok());
    }
}

#[test]
fn commander_and_projectile_extensions_leave_older_state_intact() {
    let mut previous = fixture("8FD1415D", "sav");
    // Add a commander with a team report and a projectile in flight. Mark
    // fields immediately following the new options to detect misalignment.
    let mut commander = vec![0; 495 + 87]; // 0.5.3 CommanderState + TeamReport
    commander[493] = 1; // Some(report)
    commander[494 + 70] = 1; // Mode.Advance
    previous[3438] = 1;
    previous.splice(3439..3439, commander);
    let mut shot = vec![0; 8 + 204]; // map key + 0.5.3 Projectile
    shot[0] = 1;
    shot[8] = 1;
    shot[8 + 109] = 42; // speed_leptons_per_frame
    previous[3179] = 1;
    previous.splice(3187..3187, shot);

    let mut upgraded = migrate(&previous, version("0.5.4"), None).unwrap().bytes;
    let report = 3439 + (8 + 205) + 536;
    assert_eq!(&upgraded[report + 70..report + 72], &[0, 1]);
    upgraded.splice(report + 70..report + 71, [1, 3, 0, 4, 0, 90, 0, 0, 0]);
    let army = 3439 + (8 + 205) + 4;
    upgraded[army + 114] = 70; // front_retry
    upgraded[army + 58] = 30; // insertion_retry
    let cell = 3187 + 8 + 109;
    assert_eq!(&upgraded[cell..cell + 2], &[0, 42]);
    upgraded.splice(cell..cell + 1, [1, 3, 0, 4, 0]);
    let down = migrate(&upgraded, version("0.5.3"), None).unwrap();
    for field in [
        "approach_time",
        "front_retry",
        "insertion_retry",
        "ice_charge_cell",
    ] {
        assert!(down.omitted.contains(field), "{field}");
    }
    same_bytes(&down.bytes, &previous);
}

#[test]
fn ice_charges_and_layer_claims_match_native_defaults_and_downgrade_cleanly() {
    let current = version("0.5.4");
    let older = version("0.5.3");
    let mut native = fixture("BCC82534", "sav");
    let mut previous = fixture("8FD1415D", "sav");
    previous[24..32].copy_from_slice(&native[24..32]);
    same_bytes(&migrate(&previous, current, None).unwrap().bytes, &native);

    // One house with different mod, map, bot and seat bytes. The new claim
    // map sits between by_mod and by_map, the bot policy follows bot_seat.
    previous[77211] = 1;
    previous.splice(77219..77219, [0, 0, 0, 0, 1, 2, 4, 1]);
    native[77219] = 1;
    let mut claim = vec![0, 0, 0, 0, 1];
    claim.extend(0u64.to_le_bytes());
    claim.extend([2, 4, 1]);
    claim.extend(0u32.to_le_bytes()); // Compatibility
    native.splice(77227..77227, claim);
    same_bytes(&migrate(&previous, current, None).unwrap().bytes, &native);

    native[77243] = 1; // StandardPlayer
    native[77232] = 1;
    native.splice(77240..77240, [1, 8]); // layer 1 claims a domain
    native[72207] = 1; // WorldMap.ice_charges
    let mut charge = vec![3, 0, 4, 0]; // cell (3, 4)
    charge.extend([0; 32]); // Bomb with no planter, sound or weapon
    native.splice(72215..72215, charge);
    same_bytes(&migrate(&native, current, None).unwrap().bytes, &native);
    let down = migrate(&native, older, None).unwrap();
    for field in ["ice_charges", "by_mod_layer", "bot_policy"] {
        assert!(down.omitted.contains(field), "{field}");
    }
    same_bytes(&down.bytes, &previous);
}

#[test]
fn stacked_module_sources_cannot_be_reinterpreted_as_base_modules() {
    let mut save = fixture("BCC82534", "sav");
    save[77243] = 1; // ClientMessages.pending
    let mut message = vec![3, 0, 0, 0, 1]; // ModuleSource.ModLayer(1)
    message.extend([0; 16]); // sender and empty data
    save.splice(77251..77251, message);
    same_bytes(
        &migrate(&save, version("0.5.4"), None).unwrap().bytes,
        &save,
    );
    let err = migrate(&save, version("0.5.3"), None).err().unwrap();
    assert!(format!("{err:#}").contains("ModuleSource.ModLayer"));
    save[77251] = 2; // Bot(1) retains its tag across the boundary.
    assert!(migrate(&save, version("0.5.3"), None).is_ok());
}

#[test]
fn offline_profiles_keep_the_original_digest_only_for_processed_rules() {
    let mut save = fixture("8FD1415D", "sav");
    let rules = header(&save).unwrap().rules_offset;
    let digest = 0x1234_5678_9abc_def0u64;
    save[rules..rules + 8].copy_from_slice(&digest.to_le_bytes());
    let target = version("0.5.4");
    let converted_hash = |bytes: &[u8]| {
        let result = migrate(bytes, target, None).unwrap();
        header(&result.bytes).unwrap().rules_hash
    };
    let name = b"vera20k.MatchCheat.v1";
    let mut section = (name.len() as u64).to_le_bytes().to_vec();
    section.extend(name);
    section.extend([0; 24]); // entries, key_order, projected_values

    // The same section in an extension's private rules_ini has no effect.
    let mut extension = save.clone();
    let mut ini = vec![1];
    ini.extend(1u64.to_le_bytes());
    ini.extend(&section);
    extension.splice(77130..77131, ini);
    assert_eq!(converted_hash(&extension), 0);

    // The engine checks the section name, even before validating its contents.
    save[77503] += 1; // ProcessedRulesLayers.ini.sections
    save.splice(77511..77511, section);
    assert_eq!(converted_hash(&save), digest);
    save[77519] = b'X';
    assert_eq!(converted_hash(&save), 0);
}

#[test]
fn stacked_mod_messages_require_a_target_that_understands_the_layer() {
    let older = version("0.5.3");
    let queued = |tag, payload: &[u8]| with_command("BCC82534", 76661, tag, payload);
    for source in [0, 1, 128, 129, 159] {
        let mut message = [0; 9]; // ModuleMessage with empty data
        message[0] = source;
        let mut record = [0; 111];
        record[0] = 0x34;
        record[7] = source;
        for save in [queued(47, &message), queued(45, &record)] {
            let result = migrate(&save, older, None);
            if source < 2 {
                result.unwrap();
            } else {
                let err = result.err().unwrap();
                assert!(format!("{err:#}").contains("ModuleSource.ModLayer"));
            }
        }
        record[0] = 0x04; // The same byte in a MegaMission belongs to an ID.
        assert!(migrate(&queued(45, &record), older, None).is_ok());
    }
}

#[test]
fn build_version_precedes_the_body_and_never_overrides_the_layout() {
    let native = fixture("B43DEA87", "sav");
    let previous = fixture("BCC82534", "sav");
    let h = header(&native).unwrap();
    let old = header(&previous).unwrap();
    assert_eq!(h.build_version, "0.5.5");
    assert!(old.build_version.is_empty());
    assert_eq!(h.len, old.len + 8 + h.build_version.len());
    for end in old.len..h.len {
        assert!(header(&native[..end]).is_err());
    }
    let mut invalid = native.clone();
    invalid[h.len - 1] = 0xff;
    assert!(header(&invalid).is_err());

    let current = version("0.5.5");
    let older = version("0.5.4");
    let expected = migrate(&native, older, None).unwrap().bytes;
    for label in ["", "0.5.4", "0.5.5-preview"] {
        let mut save = native[..old.len].to_vec();
        save.extend((label.len() as u64).to_le_bytes());
        save.extend(label.as_bytes());
        save.extend(&native[h.len..]);
        let parsed = header(&save).unwrap();
        assert_eq!(parsed.build_version, label);
        assert_eq!(parsed.len, old.len + 8 + label.len());
        same_bytes(&migrate(&save, current, None).unwrap().bytes, &save);
        same_bytes(&migrate(&save, older, None).unwrap().bytes, &expected);
    }
}

#[test]
fn laser_trails_follow_manager_stores_and_precede_client_data() {
    let mut old = fixture("v0.4.0-alpha", "sav");
    let tail = b"client data";
    old.extend(tail);
    let current = version("0.5.5");
    let mut save = migrate(&old, current, None).unwrap().bytes;
    let at = save.len() - tail.len() - 1;
    assert_eq!(save[at], 0); // saved_laser_trails = None
    let mut trails = vec![1];
    trails.extend(1u64.to_le_bytes()); // one owner
    trails.extend(0u32.to_le_bytes()); // Techno
    trails.extend(2u64.to_le_bytes());
    trails.extend([0; 6]); // optional types and house, tunnel and drop pod flags
    trails.extend(0u64.to_le_bytes()); // no suppressed attachments
    trails.extend(1u64.to_le_bytes()); // one trail
    trails.extend([0; 20]); // type, Intrinsic, FLH
    trails.extend([0, 1]); // off turret, Some(last_location)
    trails.extend([3i32, 4, 5].map(i32::to_le_bytes).concat());
    trails.extend([1, 0, 220, 10, 20]); // visible, uncloaked, RGB
    save.splice(at..at + 1, trails);
    same_bytes(&migrate(&save, current, None).unwrap().bytes, &save);
    let result = migrate(&save, Version::FIRST, Some(&old)).unwrap();
    assert!(result.omitted.contains("saved_laser_trails"));
    same_bytes(&result.bytes, &old);
}

#[test]
fn takeover_settings_and_weapon_extensions_match_native_defaults() {
    let current = version("0.5.5");
    let older = version("0.5.4");
    let mut native = fixture("B43DEA87", "sav");
    let mut previous = fixture("BCC82534", "sav");
    previous[24..32].copy_from_slice(&native[24..32]); // same description
    same_bytes(&migrate(&previous, current, None).unwrap().bytes, &native);

    // Change fields in reverse order to keep offsets relative to the fixture.
    native.splice(87646..87648, [1, 40, 0, 0, 0, 1]); // InitialStrength, reached
    native[85795] = 1; // revenge_weapon = Some("Zap")
    native.splice(85796..85796, 3u64.to_le_bytes().into_iter().chain(*b"Zap"));
    native[84671] = 1; // phobos_voice_weapon_attacks = [None]
    native.insert(84679, 0);
    native[84670] = 1; // read_multi_weapon
    native[84563..84567].copy_from_slice(&2i32.to_le_bytes()); // ForceWeapon
    native.splice(78866..78875, [0]); // kratos_attach_effect_types = None
    native[736] = 1; // computer_takeover enabled, nobody under AI control
    native[486] = 1; // one player choosing a dropship loadout
    native.splice(494..494, [0, 0, 0, 0, 91, 0, 0, 0]);
    native[362] = 1; // player_signs[0] = Some(91)
    native.splice(370..370, [0, 1, 91, 0, 0, 0]);
    same_bytes(&migrate(&native, current, None).unwrap().bytes, &native);
    let down = migrate(&native, older, None).unwrap();
    for field in [
        "build_version",
        "computer_takeover",
        "player_signs",
        "choosing",
        "kratos_attach_effect_types",
        "phobos_weapon_selection",
        "phobos_voice_weapon_attacks",
        "revenge_weapon",
        "phobos_initial_strength",
    ] {
        assert!(down.omitted.contains(field), "{field}");
    }
    same_bytes(&down.bytes, &previous);
}

#[test]
fn an_active_computer_takeover_cannot_lose_the_original_player_seat() {
    let mut save = fixture("B43DEA87", "sav");
    save[736] = 1; // GameOptions.computer_takeover
    save[3410] = 1; // HouseUiName.Computer
    save[3465..3467].fill(0); // is_human, player_control
    // stand_in retains the player's TypeName, Normal difficulty and presence.
    save.splice(71932..71933, [1, 0, 0, 0, 0, 1, 0, 0, 0, 0]);
    same_bytes(
        &migrate(&save, version("0.5.5"), None).unwrap().bytes,
        &save,
    );
    let err = migrate(&save, version("0.5.4"), None).err().unwrap();
    assert!(format!("{err:#}").contains("HouseState.stand_in"));
}

#[test]
fn pending_takeover_commands_require_a_target_that_understands_them() {
    let older = version("0.5.4");
    let queued = |tag, payload: &[u8]| with_command("B43DEA87", 76740, tag, payload);
    // HandOver to a computer and Presence with the player's last known frame.
    for (tag, opcode, name, payload) in [
        (55, 0x3a, "HandOver", &[0, 0, 0, 0, 1, 0, 0, 0, 2][..]),
        (56, 0x3b, "Presence", &[1, 91, 0, 0, 0][..]),
    ] {
        let mut record = [0; 111];
        record[0] = opcode;
        record[7..12].copy_from_slice(&payload[..5]);
        if tag == 55 {
            record[11] = 2; // A record uses a single controller byte.
        }
        for save in [queued(tag, payload), queued(45, &record)] {
            let err = migrate(&save, older, None).err().unwrap();
            assert!(format!("{err:#}").contains(name));
        }
        record[0] = 0x04;
        record[7] = opcode; // Part of a MegaMission source ID.
        assert!(migrate(&queued(45, &record), older, None).is_ok());
    }
}

#[test]
fn downgrade_masks_only_the_flags_missing_in_the_target() {
    let mut latest = fixture("B43DEA87", "sav");
    // Stock multiplayer RulePolicy in the frozen engine worlds. Retaining
    // an unknown bit makes the older client demand a custom continuation.
    let stock = 0x1_79fb_c1ffu64;
    let commander = 1 << 33;
    let bot_economy = 1 << 34;
    let player_harvest = 1 << 35;
    let existing = stock | commander | bot_economy;
    // The fixture was upgraded from an earlier game. New games set bit 35.
    assert_eq!(&latest[344..352], &existing.to_le_bytes());
    latest[344..352].copy_from_slice(&(existing | player_harvest).to_le_bytes());
    assert_eq!(
        &migrate(&latest, version("0.5.5"), None).unwrap().bytes[344..352],
        &(existing | player_harvest).to_le_bytes()
    );
    for (target, offset, expected) in [
        ("0.4.5", 299, stock),
        ("0.4.6", 299, stock | commander),
        ("0.5.0", 331, stock | commander),
        ("0.5.4", 331, existing),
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
    let h = header(&plain).unwrap();
    let len = h.len;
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
        ("0.5.2", true),
        ("0.5.3", true),
        ("0.5.4", true),
        ("0.5.5", true),
    ] {
        let to = version(name);
        let converted = migrate(&stored, to, None).unwrap();
        let head = header(&converted.bytes).unwrap();
        assert_eq!(head.compressed, compressed);
        let len = head.len;
        if name == "0.5.0" {
            same_bytes(&stored, &converted.bytes);
        }
        if to == Version::LAST {
            let back = migrate(&converted.bytes, version("0.5.0"), None).unwrap();
            let mut expected = stored.clone();
            expected[h.rules_offset..h.rules_offset + 8].fill(0);
            same_bytes(&back.bytes, &expected);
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
