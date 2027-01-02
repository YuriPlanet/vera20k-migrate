//! Read the stock writer's snapshot-layout --describe grammar once. Names
//! refer to nodes by index, including recursive and generic serde types.
use std::collections::HashMap;
use std::sync::LazyLock;

use crate::Version;

pub(crate) static SCHEMA: LazyLock<Schema> = LazyLock::new(Schema::parse);
pub(crate) const COMMAND_RECORD_LEN: usize = 111;

pub(crate) struct Schema {
    pub root: Kind,
    pub nodes: Vec<(&'static str, Kind)>,
}

pub(crate) enum Kind {
    Fixed(usize),
    Bool,
    Text,
    Option(Box<Kind>),
    Seq(Box<Kind>),
    Map(Box<Kind>, Box<Kind>),
    CommandRecord,
    Tuple(Vec<Kind>),
    Struct(Vec<Field>),
    Enum(Vec<Field>),
    Named(usize),
}

pub(crate) struct Field {
    pub name: &'static str,
    pub kind: Kind,
    pub since: Version,
    pub fill: Vec<u8>,
}

// Only the embedded descriptions are parsed here, never user input.
struct Parser {
    ids: HashMap<&'static str, usize>,
    changes: HashMap<(&'static str, &'static str), (Version, Vec<u8>)>,
}

impl Schema {
    fn parse() -> Self {
        let mut lines = include_str!("../schemas/snapshot.txt").lines();
        let root = lines.next().unwrap();
        let types: Vec<_> = lines.map(|l| l.split_once(' ').unwrap()).collect();
        let mut parser = Parser {
            ids: types
                .iter()
                .enumerate()
                .map(|(i, (name, _))| (*name, i))
                .collect(),
            changes: HashMap::new(),
        };
        for line in include_str!("../schemas/changes.txt")
            .lines()
            .chain(include_str!("../schemas/supplement.txt").lines())
        {
            let mut parts = line.split_ascii_whitespace();
            let label = parts.next().unwrap();
            let version = Version::all().find(|v| v.name() == label).unwrap();
            let owner = parts.next().unwrap();
            let key = parts.next().unwrap().trim_start_matches('@');
            let hex = parts.next().unwrap_or("");
            let fill = (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                .collect();
            assert!(
                parser
                    .changes
                    .insert((owner, key), (version, fill))
                    .is_none()
            );
        }
        let nodes = types
            .into_iter()
            .map(|(name, body)| {
                let owner = name.split('#').next().unwrap();
                let kind = if let Some(variants) = body.strip_prefix("enum") {
                    let fields = members(variants).map(|part| {
                        let at = part.find(['{', '(']).unwrap_or(part.len());
                        parser.field(owner, &part[..at], parser.shape("", &part[at..]))
                    });
                    Kind::Enum(fields.collect())
                } else {
                    parser.shape(owner, body.strip_prefix("struct").unwrap())
                };
                (owner, kind)
            })
            .collect();
        Self {
            root: parser.kind(root),
            nodes,
        }
    }
}

/// Strip a pair of delimiters and split on top-level commas only.
fn members(text: &'static str) -> impl Iterator<Item = &'static str> {
    let mut depth = 0;
    text[1..text.len() - 1]
        .split(move |c| {
            match c {
                '(' | '{' | '<' => depth += 1,
                ')' | '}' | '>' => depth -= 1,
                _ => {}
            }
            depth == 0 && c == ','
        })
        .filter(|s| !s.is_empty())
}

impl Parser {
    fn field(&self, owner: &'static str, name: &'static str, kind: Kind) -> Field {
        let (since, fill) = self
            .changes
            .get(&(owner, name))
            .cloned()
            .unwrap_or((Version::FIRST, Vec::new()));
        Field {
            name,
            kind,
            since,
            fill,
        }
    }

    fn shape(&self, owner: &'static str, text: &'static str) -> Kind {
        if text.is_empty() {
            Kind::Fixed(0)
        } else if text.starts_with('{') {
            Kind::Struct(
                members(text)
                    .map(|part| {
                        let (name, ty) = part.split_once(':').unwrap();
                        self.field(owner, name, self.kind(ty))
                    })
                    .collect(),
            )
        } else {
            self.kind(text)
        }
    }

    fn kind(&self, text: &'static str) -> Kind {
        match text {
            "unit" => Kind::Fixed(0),
            "u8" | "i8" => Kind::Fixed(1),
            "u16" | "i16" => Kind::Fixed(2),
            "u32" | "i32" | "f32" => Kind::Fixed(4),
            "u64" | "i64" | "f64" => Kind::Fixed(8),
            "u128" | "i128" => Kind::Fixed(16),
            "bool" => Kind::Bool,
            "str" => Kind::Text,
            "bytes" => Kind::Seq(Box::new(Kind::Fixed(1))),
            // The engine serializes CommandRecord as a bare [u8; 111]
            // in the command queues, planning paths and pending orders.
            t if t.starts_with('(') && members(t).eq(["u8"; COMMAND_RECORD_LEN]) => {
                Kind::CommandRecord
            }
            t if t.starts_with('(') => Kind::Tuple(members(t).map(|x| self.kind(x)).collect()),
            t if t.starts_with("option<") => Kind::Option(Box::new(self.kind(&t[7..t.len() - 1]))),
            t if t.starts_with("seq<") => Kind::Seq(Box::new(self.kind(&t[4..t.len() - 1]))),
            t if t.starts_with("map<") => {
                let mut pair = members(&t[3..]);
                Kind::Map(
                    Box::new(self.kind(pair.next().unwrap())),
                    Box::new(self.kind(pair.next().unwrap())),
                )
            }
            _ => Kind::Named(
                *self
                    .ids
                    .get(text)
                    .unwrap_or_else(|| panic!("unknown schema type {text}")),
            ),
        }
    }
}

#[test]
fn all_changes_resolve_to_fields_and_variants() {
    for line in include_str!("../schemas/changes.txt")
        .lines()
        .chain(include_str!("../schemas/supplement.txt").lines())
    {
        let cols: Vec<_> = line.split_ascii_whitespace().collect();
        let ty = match cols[1] {
            // The desktop snapshot inlines the header and omits TerrainObjectType.
            "GameSnapshotHeader" => "GameSnapshot",
            "TerrainObjectType" => continue,
            ty => ty,
        };
        let name = cols[2].trim_start_matches('@');
        assert!(
            SCHEMA.nodes.iter().any(|(owner, kind)| {
                if *owner != ty {
                    return false;
                }
                let fields = match kind {
                    Kind::Struct(f) if !cols[2].starts_with('@') => f,
                    Kind::Enum(f) if cols[2].starts_with('@') => f,
                    _ => return false,
                };
                fields
                    .iter()
                    .any(|f| f.name == name && f.since.name() == cols[0])
            }),
            "{line}"
        );
    }
}
