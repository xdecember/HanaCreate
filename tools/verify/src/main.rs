//! Stream every member named by an archive fixture manifest out of a ZIP container and compare its
//! size and SHA-256. The toolkits point it at an APK or an IPA, and it reads a plain ZIP the same
//! way because all three use the ZIP directory. The run is bounded: one member is held at a time.
//! Results can be written to SQLite and to stdout as JSON.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::Deserialize;
use sha2::{Digest, Sha256};

const EOCD: u32 = 0x0605_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const LOCAL: u32 = 0x0403_4b50;
/// The engine library alone is 195 MB, and a DEX is under 10 MB. This bound keeps one member
/// in memory without refusing a real APK member.
const MAX_ENTRY: u64 = 512 << 20;

#[derive(Deserialize)]
struct Manifest {
    manifest_version: u32,
    archive: ArchiveInfo,
    members: Vec<Member>,
}

#[derive(Deserialize)]
struct ArchiveInfo {
    sha256: String,
}

#[derive(Deserialize)]
struct Member {
    path: String,
    bytes: u64,
    sha256: Option<String>,
    #[serde(default)]
    group: String,
}

struct ZipEntry {
    method: u16,
    compressed: u64,
    uncompressed: u64,
    local_offset: u64,
}

struct ZipIndex {
    entries: HashMap<String, ZipEntry>,
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    data.get(at..at.checked_add(2)?).and_then(|slice| slice.try_into().ok()).map(u16::from_le_bytes)
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    data.get(at..at.checked_add(4)?).and_then(|slice| slice.try_into().ok()).map(u32::from_le_bytes)
}

fn read_at(file: &mut File, offset: u64, length: usize) -> Result<Vec<u8>, String> {
    file.seek(SeekFrom::Start(offset)).map_err(|error| error.to_string())?;
    let mut data = vec![0u8; length];
    file.read_exact(&mut data).map_err(|error| error.to_string())?;
    Ok(data)
}

fn load_index(path: &Path) -> Result<ZipIndex, String> {
    let mut file = File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let length = file.metadata().map_err(|error| error.to_string())?.len();
    let tail_length = usize::try_from(length.min(65_557)).map_err(|_| "archive is too large")?;
    let tail = read_at(&mut file, length - tail_length as u64, tail_length)?;
    let at = tail
        .windows(4)
        .rposition(|window| window == EOCD.to_le_bytes())
        .ok_or("the archive has no end-of-central-directory record")?;
    let count = u16_at(&tail, at + 10).ok_or("the archive's entry count is truncated")?;
    let directory_size = u32_at(&tail, at + 12).ok_or("the archive's directory size is truncated")?;
    let directory_offset = u32_at(&tail, at + 16).ok_or("the archive's directory offset is truncated")?;
    if count == u16::MAX || directory_size == u32::MAX || directory_offset == u32::MAX {
        return Err("the archive uses ZIP64; this verifier does not read it".to_owned());
    }
    if directory_size > 64 << 20 {
        return Err("the archive's central directory is larger than 64 MiB".to_owned());
    }
    let directory = read_at(&mut file, u64::from(directory_offset), directory_size as usize)?;
    let mut entries = HashMap::new();
    let mut cursor = 0usize;
    for _ in 0..count {
        if u32_at(&directory, cursor) != Some(CENTRAL) {
            return Err("a central directory record is missing".to_owned());
        }
        let method = u16_at(&directory, cursor + 10).ok_or("a ZIP method is truncated")?;
        let compressed = u64::from(u32_at(&directory, cursor + 20).ok_or("a ZIP size is truncated")?);
        let uncompressed = u64::from(u32_at(&directory, cursor + 24).ok_or("a ZIP size is truncated")?);
        let name_length = usize::from(u16_at(&directory, cursor + 28).ok_or("a ZIP name length is truncated")?);
        let extra_length = usize::from(u16_at(&directory, cursor + 30).ok_or("a ZIP extra length is truncated")?);
        let comment_length = usize::from(u16_at(&directory, cursor + 32).ok_or("a ZIP comment length is truncated")?);
        let local_offset = u64::from(u32_at(&directory, cursor + 42).ok_or("a ZIP local offset is truncated")?);
        let name_at = cursor + 46;
        let name = directory
            .get(name_at..name_at + name_length)
            .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
            .ok_or("a ZIP name is truncated")?;
        entries.insert(name, ZipEntry { method, compressed, uncompressed, local_offset });
        cursor = name_at
            .checked_add(name_length)
            .and_then(|value| value.checked_add(extra_length))
            .and_then(|value| value.checked_add(comment_length))
            .ok_or("a ZIP record length overflows")?;
    }
    Ok(ZipIndex { entries })
}

fn read_entry(file: &mut File, index: &ZipIndex, name: &str) -> Result<Vec<u8>, String> {
    let entry = index.entries.get(name).ok_or_else(|| format!("{name}: member is missing"))?;
    if entry.compressed > MAX_ENTRY || entry.uncompressed > MAX_ENTRY {
        return Err(format!("{name}: member is larger than 512 MiB"));
    }
    let header = read_at(file, entry.local_offset, 30)?;
    if u32_at(&header, 0) != Some(LOCAL) {
        return Err(format!("{name}: local header is missing"));
    }
    let name_length = usize::from(u16_at(&header, 26).ok_or("a local name length is truncated")?);
    let extra_length = usize::from(u16_at(&header, 28).ok_or("a local extra length is truncated")?);
    let data_at = entry
        .local_offset
        .checked_add(30)
        .and_then(|value| value.checked_add(name_length as u64))
        .and_then(|value| value.checked_add(extra_length as u64))
        .ok_or("a local data offset overflows")?;
    let compressed = read_at(file, data_at, entry.compressed as usize)?;
    let bytes = match entry.method {
        0 => compressed,
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(&compressed, entry.uncompressed as usize)
            .map_err(|error| format!("{name}: {error:?}"))?,
        method => return Err(format!("{name}: ZIP method {method} is not supported")),
    };
    if bytes.len() as u64 != entry.uncompressed {
        return Err(format!("{name}: {} bytes inflated, {} recorded", bytes.len(), entry.uncompressed));
    }
    Ok(bytes)
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(64);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

struct Check {
    path: String,
    group: String,
    bytes: u64,
    sha256: String,
    ok: bool,
    note: String,
}

fn verify_member(file: &mut File, index: &ZipIndex, member: &Member) -> Check {
    let expected = match &member.sha256 {
        Some(value) => value,
        None => {
            return Check {
                path: member.path.clone(),
                group: member.group.clone(),
                bytes: member.bytes,
                sha256: String::new(),
                ok: false,
                note: "manifest has no sha256; regenerate it".to_owned(),
            };
        }
    };
    match read_entry(file, index, &member.path).map(|bytes| (sha256_hex(&bytes), bytes.len() as u64)) {
        Ok((actual, length)) if actual == *expected && length == member.bytes => Check {
            path: member.path.clone(),
            group: member.group.clone(),
            bytes: length,
            sha256: actual,
            ok: true,
            note: String::new(),
        },
        Ok((actual, length)) => Check {
            path: member.path.clone(),
            group: member.group.clone(),
            bytes: length,
            note: if length != member.bytes {
                format!("size {length} != {}", member.bytes)
            } else {
                format!("sha256 {actual} != {expected}")
            },
            sha256: actual,
            ok: false,
        },
        Err(note) => Check {
            path: member.path.clone(),
            group: member.group.clone(),
            bytes: member.bytes,
            sha256: String::new(),
            ok: false,
            note,
        },
    }
}

fn write_sqlite(path: &Path, checks: &[Check]) -> Result<(), String> {
    let connection = rusqlite::Connection::open(path).map_err(|error| error.to_string())?;
    connection
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS verify (
                path TEXT PRIMARY KEY, kind TEXT NOT NULL, bytes INTEGER NOT NULL,
                sha256 TEXT NOT NULL, ok INTEGER NOT NULL, note TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )
        .map_err(|error| error.to_string())?;
    let transaction = connection.unchecked_transaction().map_err(|error| error.to_string())?;
    transaction.execute("DELETE FROM verify", []).map_err(|error| error.to_string())?;
    for check in checks {
        transaction
            .execute(
                "INSERT INTO verify VALUES (?, ?, ?, ?, ?, ?)",
                rusqlite::params![
                    check.path,
                    check.group,
                    i64::try_from(check.bytes).unwrap_or(i64::MAX),
                    check.sha256,
                    i64::from(check.ok),
                    check.note
                ],
            )
            .map_err(|error| error.to_string())?;
    }
    transaction
        .execute("INSERT OR REPLACE INTO meta VALUES ('checked_at', datetime('now'))", [])
        .map_err(|error| error.to_string())?;
    transaction.commit().map_err(|error| error.to_string())
}

fn argument(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|arg| arg == name).and_then(|at| args.get(at + 1)).cloned()
}

fn run() -> Result<i32, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let archive = argument(&args, "--apk")
        .or_else(|| argument(&args, "--ipa"))
        .or_else(|| argument(&args, "--archive"))
        .map(PathBuf::from)
        .ok_or("--archive PATH is required")?;
    let manifest_path = argument(&args, "--manifest").map(PathBuf::from).ok_or("--manifest PATH is required")?;
    let sqlite = argument(&args, "--sqlite").map(PathBuf::from);
    let check_archive_hash =
        args.iter().any(|arg| arg == "--check-apk-hash" || arg == "--check-ipa-hash" || arg == "--check-archive-hash");
    let started = Instant::now();

    let text =
        std::fs::read_to_string(&manifest_path).map_err(|error| format!("{}: {error}", manifest_path.display()))?;
    let manifest: Manifest =
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", manifest_path.display()))?;
    if manifest.manifest_version != 1 {
        return Err(format!("manifest version {} is not supported", manifest.manifest_version));
    }
    let index = load_index(&archive)?;
    let mut file = File::open(&archive).map_err(|error| error.to_string())?;
    if check_archive_hash {
        let archive_bytes = file.metadata().map_err(|error| error.to_string())?.len();
        let mut hashed_bytes = 0u64;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0u8; 1 << 20];
        loop {
            let read = file.read(&mut buffer).map_err(|error| error.to_string())?;
            if read == 0 {
                break;
            }
            let chunk = buffer.get(..read).ok_or("the archive read overran its buffer")?;
            hasher.update(chunk);
            hashed_bytes += read as u64;
        }
        let actual = hex(&hasher.finalize());
        if actual != manifest.archive.sha256 {
            return Err(format!(
                "archive sha256 {actual} != {} after {hashed_bytes} of {archive_bytes} bytes",
                manifest.archive.sha256
            ));
        }
        file.seek(SeekFrom::Start(0)).map_err(|error| error.to_string())?;
    }

    let mut checks = Vec::with_capacity(manifest.members.len());
    for member in &manifest.members {
        checks.push(verify_member(&mut file, &index, member));
    }
    if let Some(path) = &sqlite {
        write_sqlite(path, &checks)?;
    }

    let failures: Vec<serde_json::Value> = checks
        .iter()
        .filter(|check| !check.ok)
        .take(20)
        .map(|check| {
            serde_json::json!({
                "path": check.path.as_str(),
                "group": check.group.as_str(),
                "bytes": check.bytes,
                "sha256": check.sha256.as_str(),
                "note": check.note.as_str(),
            })
        })
        .collect();
    let checked_bytes: u64 = checks.iter().map(|check| check.bytes).sum();
    let failure_count = checks.iter().filter(|check| !check.ok).count();
    let groups = checks.len();
    let summary = serde_json::json!({
        "archive": archive.display().to_string(),
        "manifest": manifest_path.display().to_string(),
        "members": groups,
        "checked_bytes": checked_bytes,
        "failure_count": failure_count,
        "failures": failures,
        "elapsed_ms": started.elapsed().as_millis(),
        "sqlite": sqlite.as_ref().map(|path| path.display().to_string()),
    });
    println!("{}", serde_json::to_string_pretty(&summary).map_err(|error| error.to_string())?);
    Ok(if failure_count == 0 { 0 } else { 1 })
}

fn main() {
    match run() {
        Ok(code) => std::process::exit(code),
        Err(error) => {
            eprintln!("error: {error}");
            std::process::exit(2);
        }
    }
}
