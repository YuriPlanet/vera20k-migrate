//! VERA 20K envelope 2. The browser header stays outside the zlib stream.

use std::borrow::Cow;
use std::io::{Read, Write};

use anyhow::{Context, Result, ensure};
use flate2::{Compression, Decompress, FlushDecompress, Status, write::ZlibEncoder};
use rust_i18n::t;

use crate::Version;

pub const MAX_BYTES: usize = 512 * 1024 * 1024;
const MAGIC: &[u8; 8] = b"VERA20K\0";
const ZLIB: &[u8; 8] = b"VERAZL1\0";
const MAX_HEADER: usize = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub layout: u32,
    pub description: String,
    pub map_name: String,
    pub map_hash: u64,
    pub rules_hash: u64,
    pub tick: u64,
    pub timestamp: u64,
    pub compatibility: u32,
    /// Empty for older layouts. The layout ID determines the wire format.
    pub build_version: String,
    pub compressed: bool,
    pub len: usize,
    pub rules_offset: usize,
}

#[derive(Debug)]
struct Incomplete;

impl std::fmt::Display for Incomplete {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&t!("storage.incomplete"))
    }
}

fn read<const N: usize>(input: &mut &[u8]) -> Result<[u8; N]> {
    let (bytes, rest) = input.split_first_chunk::<N>().context(Incomplete)?;
    *input = rest;
    Ok(*bytes)
}

fn string(input: &mut &[u8]) -> Result<String> {
    let len = usize::try_from(u64::from_le_bytes(read(input)?))
        .with_context(|| t!("storage.text_length"))?;
    let (bytes, rest) = input.split_at_checked(len).context(Incomplete)?;
    *input = rest;
    Ok(std::str::from_utf8(bytes)
        .with_context(|| t!("storage.utf8"))?
        .to_owned())
}

/// Read a short prefix for directory scans. Only incomplete headers need a
/// second read. Keep room for the compression marker beyond the header cap.
pub(super) fn inspect(mut file: impl Read, size: usize) -> Result<Header> {
    let limit = size.min(MAX_HEADER + ZLIB.len());
    let mut bytes = Vec::new();
    let mut end = limit.min(4096);
    loop {
        let start = bytes.len();
        bytes.resize(end, 0);
        file.read_exact(&mut bytes[start..])
            .with_context(|| t!("save.read"))?;
        match header(&bytes) {
            Ok(head) => {
                ensure!(head.len <= MAX_HEADER, t!("storage.header_size"));
                ensure!(size - head.len >= ZLIB.len(), t!("storage.body_incomplete"));
                if end - head.len < ZLIB.len() {
                    end = head.len + ZLIB.len();
                    continue;
                }
                ensure!(
                    !head.compressed || size > head.len + 16,
                    t!("storage.compressed_missing")
                );
                return Ok(head);
            }
            Err(e) if e.is::<Incomplete>() && end < limit => {}
            Err(e) => return Err(e),
        }
        end = (end * 2).min(limit);
    }
}

pub fn header(bytes: &[u8]) -> Result<Header> {
    ensure!(bytes.len() <= MAX_BYTES, t!("storage.too_large"));
    let mut input = bytes;
    ensure!(
        &read::<8>(&mut input)? == MAGIC,
        t!("storage.invalid_magic")
    );
    let version = u32::from_le_bytes(read(&mut input)?);
    ensure!(version == 2, t!("storage.envelope", version = version));
    let layout = u32::from_le_bytes(read(&mut input)?);
    let description = string(&mut input)?;
    let map_hash = u64::from_le_bytes(read(&mut input)?);
    let rules_offset = bytes.len() - input.len();
    let rules_hash = u64::from_le_bytes(read(&mut input)?);
    let tick = u64::from_le_bytes(read(&mut input)?);
    let timestamp = u64::from_le_bytes(read(&mut input)?);
    let map_name = string(&mut input)?;
    let compatibility = u32::from_le_bytes(read(&mut input)?);
    // Official desktop releases write RulesCompatibility::Retail.
    ensure!(
        compatibility == 0,
        t!("storage.capability", compatibility = compatibility)
    );
    // The writer's version is part of the plaintext prefix, even with zlib.
    let build_version = if Version::from_layout(layout)? >= Version::BUILD_VERSION {
        string(&mut input)?
    } else {
        String::new()
    };
    Ok(Header {
        layout,
        description,
        map_name,
        map_hash,
        rules_hash,
        tick,
        timestamp,
        compatibility,
        build_version,
        compressed: input.starts_with(ZLIB),
        len: bytes.len() - input.len(),
        rules_offset,
    })
}

pub fn decode<'a>(bytes: &'a [u8], header: &Header) -> Result<Cow<'a, [u8]>> {
    ensure!(bytes.len() <= MAX_BYTES, t!("storage.too_large"));
    ensure!(header.len < bytes.len(), t!("storage.body_incomplete"));
    let (prefix, body) = bytes.split_at(header.len);
    if !header.compressed {
        return Ok(Cow::Borrowed(bytes));
    }
    let mut stream = body
        .strip_prefix(ZLIB)
        .with_context(|| t!("storage.marker"))?;
    let declared = u64::from_le_bytes(read(&mut stream)?);
    ensure!(declared > 0, t!("storage.compressed_empty"));
    ensure!(
        declared <= (MAX_BYTES - prefix.len()) as u64,
        t!("storage.decoded_size")
    );

    // One extra byte leaves room for the decoder to consume the trailer
    // even when the output exactly fills the declared length.
    let mut plain = Vec::new();
    plain
        .try_reserve_exact(prefix.len() + declared as usize + 1)
        .with_context(|| t!("storage.memory"))?;
    plain.extend_from_slice(prefix);
    let mut decoder = Decompress::new(true);
    let status = decoder
        .decompress_vec(stream, &mut plain, FlushDecompress::Finish)
        .with_context(|| t!("storage.corrupt"))?;
    ensure!(status == Status::StreamEnd, t!("storage.truncated"));
    ensure!(
        decoder.total_in() == stream.len() as u64,
        t!("storage.trailing")
    );
    ensure!(
        decoder.total_out() == declared,
        t!("storage.length_mismatch")
    );
    Ok(Cow::Owned(plain))
}

pub fn encode(plain: &[u8], compressed: bool) -> Result<Vec<u8>> {
    let metadata = header(plain)?;
    ensure!(!metadata.compressed, t!("storage.already_compressed"));
    let (prefix, body) = plain.split_at(metadata.len);
    ensure!(!body.is_empty(), t!("storage.empty"));
    if !compressed {
        return Ok(plain.to_vec());
    }
    let mut output = prefix.to_vec();
    output.extend_from_slice(ZLIB);
    output.extend_from_slice(&(body.len() as u64).to_le_bytes());
    let mut encoder = ZlibEncoder::new(output, Compression::fast());
    encoder
        .write_all(body)
        .with_context(|| t!("storage.compress"))?;
    let stored = encoder.finish().with_context(|| t!("storage.finish"))?;
    ensure!(stored.len() <= MAX_BYTES, t!("storage.encoded_size"));
    Ok(stored)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Vec<u8> {
        let mut bytes = MAGIC.to_vec();
        bytes.extend(2u32.to_le_bytes());
        bytes.extend(0x9bb2_0d64u32.to_le_bytes());
        bytes.extend(6u64.to_le_bytes());
        bytes.extend("开局".as_bytes());
        for number in [11u64, 22, 33, 44] {
            bytes.extend(number.to_le_bytes());
        }
        bytes.extend(5u64.to_le_bytes());
        bytes.extend(b"a.map");
        bytes.extend(0u32.to_le_bytes());
        bytes.extend([42; 2048]);
        bytes
    }

    #[test]
    fn scan_reads_short_prefix_and_stops_immediately_on_invalid_magic() {
        let mut bytes = example();
        bytes.resize(MAX_HEADER * 2, 0);
        let mut input = bytes.as_slice();
        assert_eq!(
            inspect(&mut input, bytes.len()).unwrap(),
            header(&bytes).unwrap()
        );
        assert_eq!(bytes.len() - input.len(), 4096);
        bytes[0] ^= 1;
        let mut input = bytes.as_slice();
        assert!(inspect(&mut input, bytes.len()).is_err());
        assert_eq!(bytes.len() - input.len(), 4096);
    }

    #[test]
    fn scan_detects_zlib_across_prefix_boundaries_and_limits_the_header() {
        let sample = example();
        let h = header(&sample).unwrap();
        for len in [4092, 4096, 16385, MAX_HEADER, MAX_HEADER + 1] {
            let n = len - h.len + h.description.len();
            let mut plain = sample[..16].to_vec();
            plain.extend((n as u64).to_le_bytes());
            plain.resize(24 + n, b'x');
            plain.extend_from_slice(&sample[24 + h.description.len()..]);
            let stored = encode(&plain, true).unwrap();
            let result = inspect(stored.as_slice(), stored.len());
            if len > MAX_HEADER {
                assert!(result.is_err());
                continue;
            }
            let actual = result.unwrap();
            assert!(actual.compressed);
            assert_eq!(actual, header(&stored).unwrap());
            for end in [len - 1, len, len + 4, len + 16] {
                assert!(inspect(&stored[..end], end).is_err());
            }
        }
    }

    #[test]
    fn both_forms_preserve_header_and_body() {
        let plain = example();
        for compressed in [false, true] {
            let bytes = encode(&plain, compressed).unwrap();
            let h = header(&bytes).unwrap();
            assert_eq!(h.compressed, compressed);
            assert_eq!(h.layout, 0x9bb2_0d64);
            assert_eq!(h.description, "开局");
            assert_eq!(h.map_name, "a.map");
            assert_eq!(
                (h.map_hash, h.rules_hash, h.tick, h.timestamp),
                (11, 22, 33, 44)
            );
            assert_eq!(h.compatibility, 0);
            assert_eq!(h.rules_offset, 38);
            assert_eq!(&bytes[..h.len], &plain[..plain.len() - 2048]);
            assert_eq!(decode(&bytes, &h).unwrap(), plain);
        }
    }

    #[test]
    fn rejects_bad_header_fields() {
        let bytes = example();
        let len = header(&bytes).unwrap().len;
        for end in 0..len {
            assert!(header(&bytes[..end]).is_err());
        }
        for index in [0, 8, 23, 24, len - 4] {
            let mut damaged = bytes.clone();
            damaged[index] = 0xff;
            assert!(header(&damaged).is_err());
        }
    }

    #[test]
    fn rejects_truncated_corrupt_or_oversized_zlib() {
        let bytes = encode(&example(), true).unwrap();
        let h = header(&bytes).unwrap();
        for end in h.len..bytes.len() {
            assert!(decode(&bytes[..end], &h).is_err());
        }
        for size in [0u64, 2047, 2049, MAX_BYTES as u64, u64::MAX] {
            let mut damaged = bytes.clone();
            damaged[h.len + 8..h.len + 16].copy_from_slice(&size.to_le_bytes());
            assert!(decode(&damaged, &h).is_err());
        }
        let mut damaged = bytes.clone();
        *damaged.last_mut().unwrap() ^= 1;
        assert!(decode(&damaged, &h).is_err());
        let mut trailing = bytes;
        trailing.push(1);
        assert!(decode(&trailing, &h).is_err());
    }
}
