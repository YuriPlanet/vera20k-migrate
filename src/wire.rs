//! Walk both wire layouts in declaration order. Only insertions and
//! replacements flush a run of unchanged input bytes into the output.
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use anyhow::{Context, Result, bail, ensure};
use rust_i18n::t;

use crate::Version;
use crate::schema::{COMMAND_RECORD_LEN, Field, Kind, SCHEMA};
use crate::storage::{Header, MAX_BYTES};

// The table order is part of the format. Before 0.4.6 the same values
// were six Option<T> fields at different locations inside GameEntity.
const CACHES: [&str; 6] = [
    "miner",
    "bomb",
    "capture_manager",
    "spawn_manager",
    "slave_manager",
    "cloak",
];
static ROWS: LazyLock<[&Kind; 6]> = LazyLock::new(|| {
    let (_, Kind::Struct(fields)) = SCHEMA
        .nodes
        .iter()
        .find(|(name, _)| *name == "ManagerStores")
        .unwrap()
    else {
        panic!("{}", t!("wire.missing_manager_schema"))
    };
    std::array::from_fn(|i| {
        let Kind::Map(_, value) = &fields[i].kind else {
            panic!("{}", t!("wire.invalid_manager_schema"))
        };
        assert_eq!(fields[i].name, format!("{}s", CACHES[i]));
        value.as_ref()
    })
});

pub(crate) struct Converted {
    pub bytes: Vec<u8>,
    pub removed: BTreeSet<&'static str>,
    pub keep_rules_hash: bool,
}

struct Walker<'a> {
    input: &'a [u8],
    head: &'a Header,
    from: Version,
    to: Version,
    pos: usize,
    copied: usize,
    out: Vec<u8>,
    removed: BTreeSet<&'static str>,
    in_rules_ini: bool,
    keep_rules_hash: bool,
    rows: [BTreeMap<u64, Cow<'a, [u8]>>; 6],
    slots: Vec<(usize, usize, u64)>,
    entities: BTreeSet<u64>,
}

pub(crate) fn convert(input: &[u8], head: &Header, to: Version) -> Result<Converted> {
    let from = Version::from_layout(head.layout)?;
    let mut w = Walker {
        input,
        head,
        from,
        to,
        pos: 0,
        copied: 0,
        out: Vec::new(),
        removed: BTreeSet::new(),
        in_rules_ini: false,
        keep_rules_hash: false,
        rows: Default::default(),
        slots: Vec::new(),
        entities: BTreeSet::new(),
    };
    if from != to {
        w.out
            .try_reserve(input.len())
            .with_context(|| t!("wire.create_failed"))?;
    }
    w.visit(&SCHEMA.root, "", 0, from != to)
        .with_context(|| t!("wire.invalid_body", offset = format!("{:X}", w.pos)))?;
    if from != to {
        // The client can append presentation state beyond GameSnapshot.
        w.replace(input.len(), input.len(), &[])?;
        w.insert_slots()?;
        w.out[12..16].copy_from_slice(&to.layout().to_le_bytes());
    }
    Ok(Converted {
        bytes: w.out,
        removed: w.removed,
        keep_rules_hash: w.keep_rules_hash,
    })
}

impl<'a> Walker<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let s = self.input[self.pos..]
            .get(..n)
            .with_context(|| t!("wire.unexpected_eof"))?;
        self.pos += n;
        Ok(s)
    }

    fn number(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into()?))
    }

    fn length(&mut self) -> Result<usize> {
        let count = usize::try_from(self.number()?)?;
        ensure!(
            count <= self.input.len() - self.pos,
            t!("wire.collection_length")
        );
        Ok(count)
    }

    fn tag(&mut self) -> Result<bool> {
        match self.take(1)?[0] {
            0 => Ok(false),
            1 => Ok(true),
            v => bail!(t!("wire.invalid_tag", value = v)),
        }
    }

    fn replace(&mut self, start: usize, end: usize, value: &[u8]) -> Result<()> {
        let unchanged = self
            .input
            .get(self.copied..start)
            .with_context(|| t!("wire.overlapping_fields"))?;
        reserve_output(&mut self.out, unchanged.len() + value.len())?;
        self.out.extend_from_slice(unchanged);
        self.out.extend_from_slice(value);
        self.copied = end;
        Ok(())
    }

    fn visit(&mut self, ty: &Kind, owner: &'static str, depth: usize, edit: bool) -> Result<()> {
        ensure!(depth < 192, t!("wire.nesting_depth"));
        match ty {
            Kind::Fixed(n) => {
                self.take(*n)?;
            }
            Kind::Bool => {
                self.tag()?;
            }
            Kind::Text => {
                let len = self.length()?;
                std::str::from_utf8(self.take(len)?).with_context(|| t!("wire.invalid_utf8"))?;
            }
            Kind::Option(item) => {
                if self.tag()? {
                    self.visit(item, "", depth + 1, edit)?;
                }
            }
            Kind::Seq(item) => {
                let count = self.length()?;
                if let Kind::Fixed(n) = item.as_ref() {
                    self.take(
                        count
                            .checked_mul(*n)
                            .with_context(|| t!("wire.array_length"))?,
                    )?;
                } else {
                    for _ in 0..count {
                        self.visit(item, "", depth + 1, edit)?;
                    }
                }
            }
            Kind::Map(k, v) => {
                for _ in 0..self.length()? {
                    self.visit(k, "", depth + 1, edit)?;
                    self.visit(v, "", depth + 1, edit)?;
                }
            }
            Kind::CommandRecord => {
                let record = self.take(COMMAND_RECORD_LEN)?;
                if edit && record[0] == 0x34 {
                    self.check_module_message(record[7])?;
                }
                // Synchronized records carry an opcode instead of a Command enum tag.
                if edit && self.to < self.from {
                    let command = match record[0] {
                        0x38 => Some((Version::DROPSHIPS, "DropshipLoadout")),
                        0x39 => Some((Version::DROPSHIPS, "DropshipDraft")),
                        0x3a => Some((Version::COMPUTER_TAKEOVER, "HandOver")),
                        0x3b => Some((Version::COMPUTER_TAKEOVER, "Presence")),
                        _ => None,
                    };
                    if let Some((since, name)) = command
                        && self.from >= since
                        && self.to < since
                    {
                        bail!(t!(
                            "wire.target_variant",
                            version = self.to,
                            owner = "CommandRecord",
                            name = name
                        ));
                    }
                }
                if edit
                    && self.from >= Version::EXTENDED_ORDERS
                    && self.to < Version::EXTENDED_ORDERS
                {
                    ensure!(
                        !extended_order(record),
                        t!("wire.extended_order", version = self.to)
                    );
                }
            }
            Kind::Tuple(items) => {
                for t in items {
                    self.visit(t, "", depth + 1, edit)?;
                }
            }
            Kind::Named(i) => {
                let (name, item) = &SCHEMA.nodes[*i];
                self.visit(item, name, depth + 1, edit)?;
            }
            Kind::Enum(variants) => {
                let start = self.pos;
                let tag = u32::from_le_bytes(self.take(4)?.try_into()?) as usize;
                let v = variants
                    .get(tag)
                    .with_context(|| t!("wire.invalid_enum", owner = owner, tag = tag))?;
                ensure!(
                    v.since <= self.from,
                    t!("wire.source_variant", owner = owner, name = v.name)
                );
                if edit && v.since > self.to {
                    // Read the entire source payload before emitting a legacy variant.
                    self.visit(&v.kind, "", depth + 1, false)?;
                    self.removed.insert(v.name);
                    match (owner, v.name) {
                        ("SavedCameoId", "ClassifiedObject") => {
                            // Object(InternedId). The old client resolves its category from rules.
                            self.replace(start, start + 4, &0u32.to_le_bytes())?;
                            self.replace(start + 8, self.pos, &[])?;
                        }
                        ("AiProfile", "Adaptive") => {
                            self.replace(start, self.pos, &1u32.to_le_bytes())?
                        }
                        ("ParticleBehavesLike" | "ParticleSystemBehavesLike", "Web") => {
                            self.replace(start, self.pos, &5u32.to_le_bytes())?
                        }
                        _ => bail!(t!(
                            "wire.target_variant",
                            version = self.to,
                            owner = owner,
                            name = v.name
                        )),
                    }
                } else {
                    self.visit(&v.kind, "", depth + 1, edit)?;
                    if edit && owner == "Command" && v.name == "ModuleMessage" {
                        self.check_module_message(self.input[start + 4])?;
                    }
                }
            }
            Kind::Struct(fields) => {
                let mut id = 0;
                let start = self.pos;
                for f in fields {
                    if owner == "GameEntity" {
                        if f.name == "stable_id" {
                            id = self.number()?;
                            ensure!(
                                self.entities.insert(id),
                                t!("wire.duplicate_entity", id = id)
                            );
                            continue;
                        }
                        if let Some(index) = CACHES.iter().position(|s| *s == f.name) {
                            self.cache(index, id, depth)?;
                            continue;
                        }
                    }
                    if owner == "GameSnapshot" && f.name == "manager_stores" {
                        self.stores(depth)?;
                        continue;
                    }
                    self.field(owner, f, depth, edit)
                        .with_context(|| format!("{owner}.{}", f.name))?;
                    if owner == "OverlayCell"
                        && f.name == "overlay_id_high"
                        && self.from >= Version::WIDE_OVERLAYS
                    {
                        check_overlay(
                            &self.input[start..self.pos],
                            if edit { self.to } else { self.from },
                        )?;
                    }
                }
            }
        }
        Ok(())
    }

    fn field(&mut self, owner: &'static str, f: &Field, depth: usize, edit: bool) -> Result<()> {
        let at = self.pos;
        // migrate_named stamps the target release over the default empty string.
        if edit && owner == "GameSnapshot" && f.name == "build_version" && self.to >= f.since {
            if self.from >= f.since {
                self.visit(&f.kind, "", depth + 1, false)?;
            }
            let version = self.to.name().as_bytes();
            self.replace(at, self.pos, &(version.len() as u64).to_le_bytes())?;
            return self.replace(self.pos, self.pos, version);
        }
        if f.since > self.from {
            if edit && f.since <= self.to {
                self.replace(at, at, &f.fill)?;
                if f.fill.is_empty() {
                    let count = zero_width(&f.kind, self.to);
                    reserve_output(&mut self.out, count)?;
                    self.out.resize(self.out.len() + count, 0);
                }
            }
            return Ok(());
        }
        let drop_field = edit && f.since > self.to;
        if owner == "GeneralBuildingTypes" && f.name == "overlay_walls" {
            let count = self.length()?;
            let wide = self.from >= Version::WIDE_OVERLAYS;
            let values = self.take(
                count
                    .checked_mul(if wide { 2 } else { 1 })
                    .with_context(|| t!("wire.wall_id_length"))?,
            )?;
            if drop_field {
                self.removed.insert(f.name);
                self.replace(at, self.pos, &[])?;
            } else if edit && wide != (self.to >= Version::WIDE_OVERLAYS) {
                self.replace(at + 8, self.pos, &[])?;
                reserve_output(&mut self.out, count * if wide { 1 } else { 2 })?;
                if wide {
                    for &[low, high] in values.as_chunks::<2>().0 {
                        ensure!(high == 0 && low < 255, t!("wire.wall_id_unsupported"));
                        self.out.push(low);
                    }
                } else {
                    for &id in values {
                        self.out.extend_from_slice(&[id, 0]);
                    }
                }
            }
            return Ok(());
        }
        // Only the processed rules INI binds an offline profile to its digest.
        // Extension INIs and individual type definitions also use SavedSection.
        let rules_ini = owner == "ProcessedRulesLayers" && f.name == "ini";
        if rules_ini {
            self.in_rules_ini = true;
        }
        self.visit(&f.kind, "", depth + 1, edit && !drop_field)?;
        if rules_ini {
            self.in_rules_ini = false;
        }
        let data = &self.input[at..self.pos];
        if owner == "StoredPlanningState" && f.name == "extra_house_charges" {
            // PlanningState::restore_index requires nonnegative counters
            // with trailing zeroes trimmed, even when downgrading drops them.
            let (charges, _) = data[8..].as_chunks::<4>();
            ensure!(
                charges.last() != Some(&[0; 4])
                    && charges.iter().all(|&n| i32::from_le_bytes(n) >= 0),
                t!("wire.invalid_state")
            );
        }
        if drop_field {
            // The base fields already describe an AI. Only stand_in retains
            // the original player seat, which older games cannot restore.
            if owner == "HouseState" && f.name == "stand_in" {
                ensure!(data[0] == 0, t!("wire.active_takeover", version = self.to));
            }
            self.removed.insert(f.name);
            return self.replace(at, self.pos, &[]);
        }
        match (owner, f.name) {
            ("SavedSection", "name") if self.in_rules_ini => {
                self.keep_rules_hash |= data[8..].eq_ignore_ascii_case(b"VERA20K.MatchCheat.v1");
            }
            ("RulePolicy", "flags") if edit && self.to < self.from => {
                // Unknown bits make the older game interpret a stock match
                // as a custom one, requiring a nonexistent continuation.
                let mut flags = u64::from_le_bytes(data.try_into()?);
                if self.to < Version::STORES {
                    flags &= !(1 << 33);
                }
                if self.to < Version::WIDE_OVERLAYS {
                    flags &= !(1 << 34);
                }
                if self.to < Version::PLAYER_HARVEST {
                    flags &= !(1 << 35);
                }
                if data != flags.to_le_bytes() {
                    self.removed.insert("RulePolicy.flags");
                    self.replace(at, self.pos, &flags.to_le_bytes())?;
                }
            }
            ("GameSnapshot", "local_view" | "scenario_resources") => {
                ensure!(data.first() == Some(&1), t!("wire.missing_resources"));
            }
            ("ScenarioSession", "tick") => {
                ensure!(
                    data == self.head.tick.to_le_bytes(),
                    t!("wire.tick_mismatch")
                )
            }
            ("ScenarioSession", "map_name") => ensure!(
                data[8..] == *self.head.map_name.as_bytes(),
                t!("wire.map_name_mismatch")
            ),
            ("SavedMapMetadata", "map_hash") => ensure!(
                data == self.head.map_hash.to_le_bytes(),
                t!("wire.map_hash_mismatch")
            ),
            ("BuildingOnline", "online") | ("SavedPendingObject", "delivery_flags") => {
                let limit = if self.from < Version::STORES {
                    1
                } else if f.name == "online" {
                    2
                } else {
                    3
                };
                ensure!(data[0] <= limit, t!("wire.invalid_state"));
                if edit && self.to < Version::STORES && data[0] > 1 {
                    // Derelict -> offline. A factory retains its completion bit.
                    self.removed.insert(f.name);
                    self.replace(at, self.pos, &[data[0] & 1])?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn check_module_message(&self, source: u8) -> Result<()> {
        // Both message encodings use 128 + layer instead of a ModuleSource tag.
        if self.from >= Version::MOD_LAYERS && self.to < Version::MOD_LAYERS {
            ensure!(
                !(128..160).contains(&source),
                t!(
                    "wire.target_variant",
                    version = self.to,
                    owner = "ModuleSource",
                    name = "ModLayer"
                )
            );
        }
        Ok(())
    }

    fn manager_row(&mut self, kind: &Kind, depth: usize) -> Result<Cow<'a, [u8]>> {
        let start = self.pos;
        if (self.from < Version::STORES) == (self.to < Version::STORES) {
            self.visit(kind, "", depth + 1, self.from != self.to)?;
            return Ok(Cow::Borrowed(&self.input[start..self.pos]));
        }

        // Moving between an entity and a table can also change the row
        // itself (e.g. Bomb.seen_by_extra). Isolate its edits from the
        // enclosing removal, borrowing the source when nothing changed.
        let copied = std::mem::replace(&mut self.copied, start);
        let mark = self.out.len();
        self.visit(kind, "", depth + 1, true)?;
        let row = if self.copied == start && self.out.len() == mark {
            Cow::Borrowed(&self.input[start..self.pos])
        } else {
            self.replace(self.pos, self.pos, &[])?;
            Cow::Owned(self.out.split_off(mark))
        };
        self.copied = copied;
        Ok(row)
    }

    fn cache(&mut self, index: usize, id: u64, depth: usize) -> Result<()> {
        if self.from < Version::STORES {
            let start = self.pos;
            if self.tag()? {
                let row = self.manager_row(ROWS[index], depth)?;
                if self.to >= Version::STORES {
                    self.rows[index].insert(id, row);
                }
            }
            if self.to >= Version::STORES {
                self.replace(start, self.pos, &[])?;
            }
        } else if self.to < Version::STORES {
            // The source tables come after every entity. Record the future
            // output offsets, then fill the slots backwards in place.
            self.slots
                .push((self.out.len() + self.pos - self.copied, index, id));
        }
        Ok(())
    }

    fn stores(&mut self, depth: usize) -> Result<()> {
        let at = self.pos;
        if self.from >= Version::STORES {
            for (index, kind) in ROWS.iter().enumerate() {
                let count = self.length()?;
                ensure!(count <= self.entities.len(), t!("wire.table_too_large"));
                for _ in 0..count {
                    let id = self.number()?;
                    ensure!(
                        self.entities.contains(&id),
                        t!("wire.unknown_entity", id = id)
                    );
                    let row = self.manager_row(kind, depth)?;
                    ensure!(
                        self.rows[index].insert(id, row).is_none(),
                        t!("wire.duplicate_row", id = id)
                    );
                }
            }
            if self.to < Version::STORES {
                self.replace(at, self.pos, &[])?;
            }
        } else if self.to >= Version::STORES {
            self.replace(at, at, &[])?;
            for table in &self.rows {
                reserve_output(&mut self.out, 8)?;
                self.out
                    .extend_from_slice(&(table.len() as u64).to_le_bytes());
                for (id, row) in table {
                    reserve_output(&mut self.out, 8 + row.len())?;
                    self.out.extend_from_slice(&id.to_le_bytes());
                    self.out.extend_from_slice(row);
                }
            }
        }
        Ok(())
    }

    fn insert_slots(&mut self) -> Result<()> {
        if self.slots.is_empty() {
            return Ok(());
        }
        // One Option tag per slot. stores() already checked that every
        // payload has one matching entity, so we can size the buffer once.
        let mut shift = self
            .rows
            .iter()
            .flat_map(BTreeMap::values)
            .try_fold(self.slots.len(), |n, row| n.checked_add(row.len()))
            .with_context(|| t!("wire.table_too_large"))?;
        let mut end = self.out.len();
        reserve_output(&mut self.out, shift)?;
        self.out.resize(end + shift, 0);
        // Move each unchanged range to its final position before filling
        // the gap on its left. Adjacent slots may have identical offsets.
        for &(pos, table, id) in self.slots.iter().rev() {
            ensure!(pos <= end, t!("wire.invalid_offset"));
            self.out.copy_within(pos..end, pos + shift);
            let row = self.rows[table].get(&id).map(AsRef::as_ref);
            let payload = row.unwrap_or_default();
            shift = shift
                .checked_sub(1 + payload.len())
                .with_context(|| t!("wire.state_length"))?;
            let tag = pos + shift;
            self.out[tag] = u8::from(row.is_some());
            self.out[tag + 1..tag + 1 + payload.len()].copy_from_slice(payload);
            end = pos;
        }
        ensure!(shift == 0, t!("wire.state_length"));
        Ok(())
    }
}

// The fixed-size engine record has a seven-byte header. Only target
// kinds can carry the extended cell marker, never IDs or unused bytes.
fn extended_order(record: &[u8]) -> bool {
    const WIDE_CELL: u8 = 0x8b;
    let payload = &record[7..];
    let kinds: &[usize] = match record[0] {
        0x04 => &[11, 16, 21], // MegaMission
        0x1e | 0x2a => &[9],   // Archive or connect
        0x2c => &[4],          // Delete waypoint
        // Planning batches store the shared order from byte 5 at byte 6.
        0x37 => match payload[4] {
            0x84 => return true, // Per-actor formation destinations
            0x04 => &[12, 17, 22],
            0x2a => &[10],
            _ => return false,
        },
        _ => return false,
    };
    kinds.iter().any(|&i| payload[i] == WIDE_CELL)
}

// The first two fields of the 0.5.1 cell are Option<u8> for the low
// and high byte. ID 255 has no high byte but is reserved on old maps.
fn check_overlay(bytes: &[u8], target: Version) -> Result<()> {
    let id = match bytes {
        [0, 0] => return Ok(()),
        [1, low, 0] => u16::from(*low),
        [1, low, 1, high] => u16::from_le_bytes([*low, *high]),
        _ => bail!(t!("wire.overlay_low_byte")),
    };
    ensure!(id != u16::MAX, t!("wire.overlay_reserved"));
    ensure!(
        target >= Version::WIDE_OVERLAYS || id < 255,
        t!("wire.overlay_unsupported", id = id)
    );
    Ok(())
}

#[test]
fn rejects_reserved_and_unrepresentable_map_ids() {
    let old = Version::FIRST;
    let new = Version::WIDE_OVERLAYS;
    for id in [&[0, 0][..], &[1, 0, 0], &[1, 254, 0]] {
        check_overlay(id, old).unwrap();
        check_overlay(id, new).unwrap();
    }
    for id in [&[1, 255, 0][..], &[1, 0, 1, 1], &[1, 254, 1, 255]] {
        check_overlay(id, new).unwrap();
        assert!(check_overlay(id, old).is_err());
    }
    assert!(check_overlay(&[1, 255, 1, 255], new).is_err());
    assert!(check_overlay(&[0, 1, 1], new).is_err());
}

fn reserve_output(out: &mut Vec<u8>, additional: usize) -> Result<()> {
    let len = out
        .len()
        .checked_add(additional)
        .with_context(|| t!("wire.output_too_large"))?;
    ensure!(len <= MAX_BYTES, t!("wire.output_limit"));
    if len > out.capacity() {
        // Grow in bounded increments to avoid doubling a large snapshot
        // for a handful of inserted bytes.
        let growth = (out.capacity() / 16).max(4096);
        let capacity = len.max((out.capacity() + growth).min(MAX_BYTES));
        out.try_reserve_exact(capacity - out.len())
            .with_context(|| t!("wire.expand_failed"))?;
    }
    Ok(())
}

// Absent fields in the engine decode from zero bytes unless the historical
// writer supplies an explicit fill. Nested records must use the target shape.
fn zero_width(kind: &Kind, target: Version) -> usize {
    match kind {
        Kind::Fixed(n) => *n,
        Kind::CommandRecord => COMMAND_RECORD_LEN,
        Kind::Bool | Kind::Option(_) => 1,
        Kind::Text | Kind::Seq(_) | Kind::Map(..) => 8,
        Kind::Named(i) => zero_width(&SCHEMA.nodes[*i].1, target),
        Kind::Tuple(items) => items.iter().map(|t| zero_width(t, target)).sum(),
        Kind::Struct(fields) => fields
            .iter()
            .filter(|f| f.since <= target)
            .map(|f| zero_width(&f.kind, target))
            .sum(),
        Kind::Enum(variants) => 4 + zero_width(&variants[0].kind, target),
    }
}
