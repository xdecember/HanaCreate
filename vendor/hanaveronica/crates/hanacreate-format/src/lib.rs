//! Portable storage envelope for native HanaCreate documents.
//!
//! The document manifest belongs to HanaCreate. This crate stores that manifest and opaque,
//! content-addressed objects. It does not know about layers, tiles, brushes, HVS archives, or UI.
//! Callers should use bounded tile/operation objects so unchanged content can be reused.

use hv_identity::{ObjectId, sha256};
use std::collections::BTreeMap;
use std::fmt;
use std::io::{self, Read, Seek, SeekFrom, Write};

pub const MAGIC: [u8; 8] = *b"HNCREAT1";
pub const VERSION: u16 = 1;
pub const HEADER_BYTES: u64 = 88;
pub const INDEX_RECORD_BYTES: u64 = 64;
pub const CODEC_RAW: u8 = 0;
pub const CODEC_ZSTD: u8 = 1;
const MAX_MANIFEST_BYTES: u64 = 64 * 1024 * 1024;
const MAX_OBJECT_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_OBJECTS: u64 = 1_000_000;

#[derive(Debug)]
pub enum FormatError {
    Io(io::Error),
    Invalid(&'static str),
    Limit(&'static str),
    DigestMismatch,
    MissingObject(ObjectId),
    Compression(String),
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "I/O error: {error}"),
            Self::Invalid(reason) => write!(f, "invalid .hanacreate package: {reason}"),
            Self::Limit(reason) => write!(f, ".hanacreate limit exceeded: {reason}"),
            Self::DigestMismatch => f.write_str(".hanacreate content digest mismatch"),
            Self::MissingObject(id) => {
                write!(f, "missing .hanacreate object {}", hex(id.as_bytes()))
            }
            Self::Compression(reason) => write!(f, "compression error: {reason}"),
        }
    }
}

impl std::error::Error for FormatError {}

impl From<io::Error> for FormatError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub max_manifest_bytes: u64,
    pub max_object_bytes: u64,
    pub max_objects: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_manifest_bytes: MAX_MANIFEST_BYTES,
            max_object_bytes: MAX_OBJECT_BYTES,
            max_objects: MAX_OBJECTS,
        }
    }
}

#[derive(Default)]
pub struct PackageBuilder {
    manifest: Vec<u8>,
    objects: BTreeMap<[u8; 32], Vec<u8>>,
}

impl PackageBuilder {
    pub fn new(manifest: Vec<u8>) -> Self {
        Self {
            manifest,
            objects: BTreeMap::new(),
        }
    }

    pub fn set_manifest(&mut self, manifest: Vec<u8>) {
        self.manifest = manifest;
    }

    pub fn add_object(&mut self, bytes: Vec<u8>) -> Result<ObjectId, FormatError> {
        let digest = sha256(&bytes);
        if let Some(existing) = self.objects.get(&digest) {
            if existing != &bytes {
                return Err(FormatError::DigestMismatch);
            }
        } else {
            self.objects.insert(digest, bytes);
        }
        Ok(ObjectId::from_bytes(digest))
    }

    pub fn object_count(&self) -> usize {
        self.objects.len()
    }

    pub fn write_to<W: Write + Seek>(&self, mut output: W) -> Result<(), FormatError> {
        if self.manifest.len() as u64 > MAX_MANIFEST_BYTES {
            return Err(FormatError::Limit("manifest exceeds 64 MiB"));
        }
        if self.objects.len() as u64 > MAX_OBJECTS {
            return Err(FormatError::Limit("object count exceeds one million"));
        }
        for object in self.objects.values() {
            if object.len() as u64 > MAX_OBJECT_BYTES {
                return Err(FormatError::Limit("an object exceeds 1 GiB"));
            }
        }

        let count = self.objects.len() as u64;
        let index_len = count
            .checked_mul(INDEX_RECORD_BYTES)
            .ok_or(FormatError::Limit("object index length overflow"))?;
        let manifest_offset = HEADER_BYTES;
        let index_offset = manifest_offset
            .checked_add(self.manifest.len() as u64)
            .ok_or(FormatError::Limit("manifest offset overflow"))?;
        let data_offset = index_offset
            .checked_add(index_len)
            .ok_or(FormatError::Limit("data offset overflow"))?;

        let mut header = [0u8; HEADER_BYTES as usize];
        header[0..8].copy_from_slice(&MAGIC);
        header[8..10].copy_from_slice(&VERSION.to_le_bytes());
        header[12..20].copy_from_slice(&(self.manifest.len() as u64).to_le_bytes());
        header[20..28].copy_from_slice(&index_offset.to_le_bytes());
        header[28..36].copy_from_slice(&index_len.to_le_bytes());
        header[36..44].copy_from_slice(&data_offset.to_le_bytes());
        header[44..52].copy_from_slice(&count.to_le_bytes());
        header[52..84].copy_from_slice(&sha256(&self.manifest));

        output.seek(SeekFrom::Start(0))?;
        output.write_all(&[0u8; HEADER_BYTES as usize])?;
        output.write_all(&self.manifest)?;
        let zeroes = [0u8; 4096];
        let mut remaining_index = index_len;
        while remaining_index > 0 {
            let count = remaining_index.min(zeroes.len() as u64) as usize;
            output.write_all(&zeroes[..count])?;
            remaining_index -= count as u64;
        }

        let mut index = Vec::with_capacity(self.objects.len());
        let mut cursor = data_offset;
        for (digest, plain) in &self.objects {
            let compressed = zstd::stream::encode_all(plain.as_slice(), 3)
                .map_err(|error| FormatError::Compression(error.to_string()))?;
            let (codec, payload): (u8, &[u8]) = if compressed.len() < plain.len() {
                (CODEC_ZSTD, &compressed)
            } else {
                (CODEC_RAW, plain)
            };
            let stored_len = payload.len() as u64;
            index.push((*digest, cursor, stored_len, plain.len() as u64, codec));
            output.write_all(payload)?;
            cursor = cursor
                .checked_add(stored_len)
                .ok_or(FormatError::Limit("package length overflow"))?;
        }

        output.seek(SeekFrom::Start(index_offset))?;
        for (digest, offset, stored_len, plain_len, codec) in index {
            output.write_all(&digest)?;
            output.write_all(&offset.to_le_bytes())?;
            output.write_all(&stored_len.to_le_bytes())?;
            output.write_all(&plain_len.to_le_bytes())?;
            output.write_all(&[codec])?;
            output.write_all(&[0u8; 7])?;
        }
        output.seek(SeekFrom::Start(0))?;
        output.write_all(&header)?;
        output.flush()?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
struct ObjectRecord {
    offset: u64,
    stored_len: u64,
    plain_len: u64,
    codec: u8,
}

pub struct PackageReader<R> {
    input: R,
    manifest_offset: u64,
    manifest_len: u64,
    manifest_digest: [u8; 32],
    objects: BTreeMap<[u8; 32], ObjectRecord>,
    file_len: u64,
    limits: Limits,
}

impl<R: Read + Seek> PackageReader<R> {
    pub fn open(input: R) -> Result<Self, FormatError> {
        Self::open_with_limits(input, Limits::default())
    }

    pub fn open_with_limits(mut input: R, limits: Limits) -> Result<Self, FormatError> {
        let file_len = input.seek(SeekFrom::End(0))?;
        if file_len < HEADER_BYTES {
            return Err(FormatError::Invalid("truncated header"));
        }
        input.seek(SeekFrom::Start(0))?;
        let mut header = [0u8; HEADER_BYTES as usize];
        input.read_exact(&mut header)?;
        if header[0..8] != MAGIC {
            return Err(FormatError::Invalid("bad magic"));
        }
        if u16_at(&header, 8)? != VERSION {
            return Err(FormatError::Invalid("unsupported version"));
        }
        if u16_at(&header, 10)? != 0 || header[84..88].iter().any(|byte| *byte != 0) {
            return Err(FormatError::Invalid("reserved header bits are nonzero"));
        }

        let manifest_len = u64_at(&header, 12)?;
        let index_offset = u64_at(&header, 20)?;
        let index_len = u64_at(&header, 28)?;
        let data_offset = u64_at(&header, 36)?;
        let count = u64_at(&header, 44)?;
        let manifest_digest: [u8; 32] = header[52..84]
            .try_into()
            .map_err(|_| FormatError::Invalid("invalid manifest digest"))?;

        if manifest_len > limits.max_manifest_bytes {
            return Err(FormatError::Limit("manifest exceeds configured limit"));
        }
        if count > limits.max_objects {
            return Err(FormatError::Limit("object count exceeds configured limit"));
        }
        let expected_index_len = count
            .checked_mul(INDEX_RECORD_BYTES)
            .ok_or(FormatError::Invalid("object index length overflow"))?;
        if index_len != expected_index_len {
            return Err(FormatError::Invalid(
                "object index length does not match object count",
            ));
        }
        let expected_index_offset = HEADER_BYTES
            .checked_add(manifest_len)
            .ok_or(FormatError::Invalid("manifest length overflow"))?;
        let expected_data_offset = index_offset
            .checked_add(index_len)
            .ok_or(FormatError::Invalid("index length overflow"))?;
        if index_offset != expected_index_offset
            || data_offset != expected_data_offset
            || data_offset > file_len
        {
            return Err(FormatError::Invalid(
                "manifest, index and data offsets are inconsistent",
            ));
        }

        let mut objects = BTreeMap::new();
        input.seek(SeekFrom::Start(index_offset))?;
        let mut previous_end = data_offset;
        for _ in 0..count {
            let mut record = [0u8; INDEX_RECORD_BYTES as usize];
            input.read_exact(&mut record)?;
            let digest: [u8; 32] = record[0..32]
                .try_into()
                .map_err(|_| FormatError::Invalid("invalid object digest"))?;
            let offset = u64_at(&record, 32)?;
            let stored_len = u64_at(&record, 40)?;
            let plain_len = u64_at(&record, 48)?;
            let codec = record[56];
            if record[57..64].iter().any(|byte| *byte != 0) {
                return Err(FormatError::Invalid("reserved object bits are nonzero"));
            }
            if plain_len > limits.max_object_bytes || stored_len > limits.max_object_bytes {
                return Err(FormatError::Limit("object exceeds configured limit"));
            }
            if codec != CODEC_RAW && codec != CODEC_ZSTD {
                return Err(FormatError::Invalid("unknown object codec"));
            }
            if offset != previous_end || stored_len == 0 && plain_len != 0 {
                return Err(FormatError::Invalid("object extents are not contiguous"));
            }
            let end = offset
                .checked_add(stored_len)
                .ok_or(FormatError::Invalid("object extent overflow"))?;
            if end > file_len {
                return Err(FormatError::Invalid("object extends beyond package"));
            }
            if objects
                .insert(
                    digest,
                    ObjectRecord {
                        offset,
                        stored_len,
                        plain_len,
                        codec,
                    },
                )
                .is_some()
            {
                return Err(FormatError::Invalid("duplicate object digest"));
            }
            previous_end = end;
        }
        if previous_end != file_len {
            return Err(FormatError::Invalid("trailing or unindexed package bytes"));
        }

        Ok(Self {
            input,
            manifest_offset: HEADER_BYTES,
            manifest_len,
            manifest_digest,
            objects,
            file_len,
            limits,
        })
    }

    pub fn manifest(&mut self) -> Result<Vec<u8>, FormatError> {
        let len = usize::try_from(self.manifest_len)
            .map_err(|_| FormatError::Limit("manifest does not fit address space"))?;
        let mut bytes = vec![0u8; len];
        self.input.seek(SeekFrom::Start(self.manifest_offset))?;
        self.input.read_exact(&mut bytes)?;
        if sha256(&bytes) != self.manifest_digest {
            return Err(FormatError::DigestMismatch);
        }
        Ok(bytes)
    }

    pub fn object_count(&self) -> usize {
        self.objects.len()
    }

    pub fn read_object(&mut self, id: ObjectId) -> Result<Vec<u8>, FormatError> {
        let Some(record) = self.objects.get(id.as_bytes()).copied() else {
            return Err(FormatError::MissingObject(id));
        };
        if record.plain_len > self.limits.max_object_bytes {
            return Err(FormatError::Limit("object exceeds configured limit"));
        }
        let stored_size = usize::try_from(record.stored_len)
            .map_err(|_| FormatError::Limit("stored object does not fit address space"))?;
        let mut stored = vec![0u8; stored_size];
        self.input.seek(SeekFrom::Start(record.offset))?;
        self.input.read_exact(&mut stored)?;
        let plain = match record.codec {
            CODEC_RAW => stored,
            CODEC_ZSTD => {
                let decoder = zstd::stream::read::Decoder::new(stored.as_slice())
                    .map_err(|error| FormatError::Compression(error.to_string()))?;
                let mut limited = decoder.take(record.plain_len.saturating_add(1));
                let mut decoded =
                    Vec::with_capacity(usize::try_from(record.plain_len).unwrap_or(0));
                limited.read_to_end(&mut decoded)?;
                decoded
            }
            _ => return Err(FormatError::Invalid("unknown object codec")),
        };
        if plain.len() as u64 != record.plain_len || sha256(&plain) != *id.as_bytes() {
            return Err(FormatError::DigestMismatch);
        }
        Ok(plain)
    }

    pub fn package_len(&self) -> u64 {
        self.file_len
    }
}

fn u16_at(bytes: &[u8], offset: usize) -> Result<u16, FormatError> {
    let slice = bytes
        .get(offset..offset + 2)
        .ok_or(FormatError::Invalid("truncated u16"))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn u64_at(bytes: &[u8], offset: usize) -> Result<u64, FormatError> {
    let slice = bytes
        .get(offset..offset + 8)
        .ok_or(FormatError::Invalid("truncated u64"))?;
    let array: [u8; 8] = slice
        .try_into()
        .map_err(|_| FormatError::Invalid("invalid u64"))?;
    Ok(u64::from_le_bytes(array))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn round_trips_manifest_and_deduplicated_objects() {
        let mut builder = PackageBuilder::new(br#"{"format":1,"title":"test"}"#.to_vec());
        let pixels = vec![17u8; 256 * 256 * 4];
        let first = builder
            .add_object(pixels.clone())
            .expect("insert first object");
        let second = builder
            .add_object(pixels.clone())
            .expect("insert duplicate object");
        assert_eq!(first, second);
        assert_eq!(builder.object_count(), 1);

        let mut cursor = Cursor::new(Vec::new());
        builder.write_to(&mut cursor).expect("write package");
        cursor.set_position(0);
        let mut reader = PackageReader::open(cursor).expect("open package");
        assert_eq!(
            reader.manifest().expect("read manifest"),
            br#"{"format":1,"title":"test"}"#
        );
        assert_eq!(reader.object_count(), 1);
        assert_eq!(reader.read_object(first).expect("read object"), pixels);
    }

    #[test]
    fn v1_writer_preserves_existing_package_bytes() {
        let mut builder = PackageBuilder::new(br#"{"format":1,"title":"golden"}"#.to_vec());
        builder.add_object(vec![17u8; 8192]).unwrap();
        builder
            .add_object((0..4096).map(|n| (n % 251) as u8).collect())
            .unwrap();
        let mut output = Cursor::new(Vec::new());
        builder.write_to(&mut output).unwrap();
        let bytes = output.into_inner();
        let digest = sha256(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        assert_eq!(bytes.len(), 533);
        assert_eq!(
            digest,
            "54f7cb918112303af853c971b1e3c2665dff9564d7cc7feb818107d9b9024e10"
        );
    }

    #[test]
    fn rejects_trailing_bytes() {
        let builder = PackageBuilder::new(Vec::new());
        let mut cursor = Cursor::new(Vec::new());
        builder.write_to(&mut cursor).expect("write package");
        cursor.get_mut().push(0);
        cursor.set_position(0);
        assert!(matches!(
            PackageReader::open(cursor),
            Err(FormatError::Invalid(_))
        ));
    }

    #[test]
    fn detects_manifest_corruption() {
        let builder = PackageBuilder::new(b"manifest".to_vec());
        let mut cursor = Cursor::new(Vec::new());
        builder.write_to(&mut cursor).expect("write package");
        cursor.get_mut()[HEADER_BYTES as usize] ^= 1;
        cursor.set_position(0);
        let mut reader = PackageReader::open(cursor).expect("open package");
        assert!(matches!(
            reader.manifest(),
            Err(FormatError::DigestMismatch)
        ));
    }

    #[test]
    fn detects_object_corruption() {
        let mut builder = PackageBuilder::new(b"{}".to_vec());
        let id = builder.add_object(vec![3u8; 4096]).expect("insert object");
        let mut cursor = Cursor::new(Vec::new());
        builder.write_to(&mut cursor).expect("write package");
        let package_len = cursor.get_ref().len();
        cursor.get_mut()[package_len - 1] ^= 1;
        cursor.set_position(0);
        let mut reader = PackageReader::open(cursor).expect("open package");
        assert!(reader.read_object(id).is_err());
    }
}
