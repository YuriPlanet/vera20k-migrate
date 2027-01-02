use anyhow::{Result, bail};
use rust_i18n::t;

use crate::releases::RELEASES;

/// Ordered by release date. Layout IDs on disk have no numerical ordering.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Version(usize);

impl Version {
    pub const FIRST: Self = Self(0);
    pub const LAST: Self = Self(RELEASES.len() - 1);
    pub(crate) const STORES: Self = Self(6);
    pub(crate) const WIDE_OVERLAYS: Self = Self(11);
    pub(crate) const EXTENDED_ORDERS: Self = Self(12);
    pub(crate) const DROPSHIPS: Self = Self(13);
    pub(crate) const MOD_LAYERS: Self = Self(14);
    pub(crate) const OFFLINE_PROFILES: Self = Self(14);
    pub(crate) const BUILD_VERSION: Self = Self(15);
    pub(crate) const COMPUTER_TAKEOVER: Self = Self(15);
    pub(crate) const PLAYER_HARVEST: Self = Self(15);

    pub fn all() -> impl DoubleEndedIterator<Item = Self> + ExactSizeIterator {
        (0..RELEASES.len()).map(Self)
    }

    pub fn from_layout(layout: u32) -> Result<Self> {
        if let Some(version) = Self::all().find(|v| v.layout() == layout) {
            return Ok(version);
        }
        bail!(t!(
            "save.unknown_layout",
            layout = format!("0x{layout:08X}"),
            first = Self::FIRST,
            last = Self::LAST
        ))
    }

    pub fn layout(self) -> u32 {
        RELEASES[self.0].1
    }

    pub fn name(self) -> &'static str {
        RELEASES[self.0].0
    }

    pub fn requires_rules(self) -> bool {
        self < Self(2)
    }

    pub fn supports_zlib(self) -> bool {
        self >= Self(4)
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}
