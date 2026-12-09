//! Reads the skill package archive: a gzip-compressed ustar stream in, the
//! package's files out. Every rule below holds before anything is written
//! to disk, and a stream that breaks one is refused whole.
//!
//! The rules:
//! - an entry is a regular file (type `0` or NUL), never a link, a
//!   directory, or an extended header;
//! - a path is `/`-separated, does not start with `/`, and each segment
//!   matches `[A-Za-z0-9._-]+` and is neither `.` nor `..`;
//! - no path repeats, and no path is a directory of another;
//! - `SKILL.md` sits at the root and its frontmatter says
//!   `name: agent-native-cli`;
//! - at most [`MAX_FILES`] files and [`MAX_UNPACKED_BYTES`] unpacked bytes.

use std::collections::HashSet;
use std::io::Read as _;

use flate2::read::GzDecoder;

use super::SKILL_NAME;

pub const MAX_FILES: usize = 512;
pub const MAX_UNPACKED_BYTES: u64 = 16 * 1024 * 1024;

const BLOCK: usize = 512;

/// The decompressed stream holds, beyond the file bytes, one header and up to
/// one block of padding per file, and the two-block end marker.
const MAX_STREAM_BYTES: u64 = MAX_UNPACKED_BYTES + (MAX_FILES as u64 + 2) * 2 * BLOCK as u64;

/// One file of the package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageFile {
    pub path: String,
    pub executable: bool,
    pub data: Vec<u8>,
}

/// Reads `gzipped` into the package's files. The error names the rule that
/// refused it.
pub fn read_package(gzipped: &[u8]) -> Result<Vec<PackageFile>, String> {
    let stream = gunzip(gzipped)?;
    let files = read_entries(&stream)?;
    check_package(&files)?;
    Ok(files)
}

/// Whether `path` is an acceptable archive path: relative, `/`-separated,
/// every segment drawn from `[A-Za-z0-9._-]`, neither `.` nor `..`, not ending
/// in `.`, and not named for a Windows device (`NUL`, `CON.txt`, `COM1`).
/// Pure, so it runs the same on every OS.
pub fn check_path(path: &str) -> Result<(), String> {
    if path.starts_with('/') {
        return Err(format!("{path:?} is an absolute path"));
    }
    for segment in path.split('/') {
        let plain = !segment.is_empty()
            && segment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
        if !plain || segment == "." || segment == ".." {
            return Err(format!(
                "{path:?} has a segment outside [A-Za-z0-9._-]+, or one that is . or .."
            ));
        }
        if segment.ends_with('.') || is_device_name(segment) {
            return Err(format!(
                "{path:?} has a segment that ends in . or names a Windows device"
            ));
        }
    }
    Ok(())
}

fn is_device_name(segment: &str) -> bool {
    let stem = segment.split('.').next().unwrap_or(segment);
    let upper = stem.to_ascii_uppercase();
    matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            upper
                .strip_prefix(prefix)
                .is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
        })
}

fn gunzip(gzipped: &[u8]) -> Result<Vec<u8>, String> {
    let mut stream = Vec::new();
    GzDecoder::new(gzipped)
        .take(MAX_STREAM_BYTES + 1)
        .read_to_end(&mut stream)
        .map_err(|e| format!("not a complete gzip stream: {e}"))?;
    if stream.len() as u64 > MAX_STREAM_BYTES {
        return Err(format!(
            "the archive unpacks to more than {} MiB",
            MAX_UNPACKED_BYTES >> 20
        ));
    }
    Ok(stream)
}

fn read_entries(stream: &[u8]) -> Result<Vec<PackageFile>, String> {
    let mut files: Vec<PackageFile> = Vec::new();
    let mut unpacked: u64 = 0;
    let mut offset = 0usize;
    loop {
        let header = stream
            .get(offset..offset + BLOCK)
            .ok_or("the archive ends before its end marker")?;
        if header.iter().all(|b| *b == 0) {
            if stream[offset..].iter().any(|b| *b != 0) {
                return Err("data follows the archive's end marker".into());
            }
            return Ok(files);
        }
        let entry = Header::parse(header)?;
        if files.len() >= MAX_FILES {
            return Err(format!("the archive holds more than {MAX_FILES} files"));
        }
        unpacked += entry.size;
        if unpacked > MAX_UNPACKED_BYTES {
            return Err(format!(
                "the archive unpacks to more than {} MiB",
                MAX_UNPACKED_BYTES >> 20
            ));
        }
        let size = entry.size as usize;
        let start = offset + BLOCK;
        let end = start + size;
        let next = start + size.next_multiple_of(BLOCK);
        let data = stream
            .get(start..end)
            .filter(|_| next <= stream.len())
            .ok_or_else(|| format!("{:?} is cut short", entry.path))?;
        files.push(PackageFile {
            path: entry.path,
            executable: entry.executable,
            data: data.to_vec(),
        });
        offset = next;
    }
}

struct Header {
    path: String,
    size: u64,
    executable: bool,
}

impl Header {
    fn parse(block: &[u8]) -> Result<Header, String> {
        let checksum = octal(&block[148..156]).ok_or("an entry's checksum is not octal")?;
        let computed: u64 = block
            .iter()
            .enumerate()
            .map(|(i, b)| {
                if (148..156).contains(&i) {
                    32
                } else {
                    u64::from(*b)
                }
            })
            .sum();
        if checksum != computed {
            return Err("an entry's header checksum does not match".into());
        }
        if &block[257..262] != b"ustar" {
            return Err("an entry is not in ustar format".into());
        }
        let name_len = block[..100].iter().position(|b| *b == 0).unwrap_or(100);
        let path = std::str::from_utf8(&block[..name_len])
            .map_err(|_| "an entry's path is not UTF-8".to_string())?
            .to_string();
        if !matches!(block[156], b'0' | 0) {
            return Err(format!("{path:?} is not a regular file"));
        }
        if block[345..500].iter().any(|b| *b != 0) {
            return Err(format!("{path:?} uses a path prefix"));
        }
        check_path(&path)?;
        let size = octal(&block[124..136]).ok_or_else(|| format!("{path:?} has no octal size"))?;
        let mode = octal(&block[100..108]).ok_or_else(|| format!("{path:?} has no octal mode"))?;
        Ok(Header {
            path,
            size,
            executable: mode & 0o111 != 0,
        })
    }
}

/// An octal number in a header field, padded with spaces or NULs.
fn octal(field: &[u8]) -> Option<u64> {
    let text = std::str::from_utf8(field).ok()?;
    let digits = text.trim_matches(|c| c == ' ' || c == '\0');
    if digits.is_empty() || !digits.bytes().all(|b| (b'0'..=b'7').contains(&b)) {
        return None;
    }
    u64::from_str_radix(digits, 8).ok()
}

fn check_package(files: &[PackageFile]) -> Result<(), String> {
    let paths: HashSet<&str> = files.iter().map(|f| f.path.as_str()).collect();
    if paths.len() != files.len() {
        return Err("a path appears twice".into());
    }
    for file in files {
        for (at, _) in file.path.match_indices('/') {
            if paths.contains(&file.path[..at]) {
                return Err(format!(
                    "{:?} is a file and also a directory of {:?}",
                    &file.path[..at],
                    file.path
                ));
            }
        }
    }
    let skill = files
        .iter()
        .find(|f| f.path == "SKILL.md")
        .ok_or("SKILL.md is not at the root")?;
    match frontmatter_name(&skill.data) {
        Some(name) if name == SKILL_NAME => Ok(()),
        Some(name) => Err(format!(
            "SKILL.md names the skill {name:?}, not {SKILL_NAME:?}"
        )),
        None => Err("SKILL.md has no frontmatter name".into()),
    }
}

/// The first top-level `name:` in the frontmatter block that opens the file.
fn frontmatter_name(skill_md: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(skill_md).ok()?;
    let body = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))?;
    for line in body.lines() {
        if line.trim_end() == "---" {
            return None;
        }
        if let Some(value) = line.strip_prefix("name:") {
            let value = value.trim();
            let unquoted = [('"', '"'), ('\'', '\'')]
                .iter()
                .find_map(|(open, close)| value.strip_prefix(*open)?.strip_suffix(*close))
                .unwrap_or(value);
            return Some(unquoted.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    fn entry(path: &str, typeflag: u8, data: &[u8]) -> Vec<u8> {
        let mut h = [0u8; BLOCK];
        h[..path.len()].copy_from_slice(path.as_bytes());
        h[100..108].copy_from_slice(b"0000644\0");
        h[124..136].copy_from_slice(format!("{:011o}\0", data.len()).as_bytes());
        h[148..156].copy_from_slice(b"        ");
        h[156] = typeflag;
        h[257..263].copy_from_slice(b"ustar\0");
        h[263..265].copy_from_slice(b"00");
        let sum: u32 = h.iter().map(|b| u32::from(*b)).sum();
        h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        let mut out = h.to_vec();
        out.extend_from_slice(data);
        out.resize(out.len().next_multiple_of(BLOCK), 0);
        out
    }

    fn stream(entries: &[Vec<u8>]) -> Vec<u8> {
        let mut out: Vec<u8> = entries.concat();
        out.resize(out.len() + 2 * BLOCK, 0);
        out
    }

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(bytes).expect("gzip");
        enc.finish().expect("gzip finish")
    }

    const SKILL_MD: &[u8] = b"---\nname: agent-native-cli\n---\n# Skill\n";

    fn valid() -> Vec<Vec<u8>> {
        vec![entry("SKILL.md", b'0', SKILL_MD), entry("a/b.md", 0, b"b")]
    }

    #[test]
    fn a_valid_stream_reads_into_its_files() {
        let files = read_package(&gzip(&stream(&valid()))).expect("valid");
        let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["SKILL.md", "a/b.md"]);
        assert_eq!(files[0].data, SKILL_MD);
        assert!(!files[0].executable);
    }

    #[test]
    fn the_execute_bit_of_the_mode_marks_an_executable_file() {
        let mut script = entry("bin.sh", b'0', b"#!/bin/sh\n");
        script[100..108].copy_from_slice(b"0000755\0");
        let sum: u32 = script[..BLOCK]
            .iter()
            .enumerate()
            .map(|(i, b)| {
                if (148..156).contains(&i) {
                    32
                } else {
                    u32::from(*b)
                }
            })
            .sum();
        script[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        let mut entries = valid();
        entries.push(script);

        let files = read_package(&gzip(&stream(&entries))).expect("valid");

        assert!(
            files
                .iter()
                .find(|f| f.path == "bin.sh")
                .unwrap()
                .executable
        );
    }

    #[test]
    fn a_path_outside_the_pattern_is_refused() {
        for path in [
            "",
            "/abs",
            "C:x",
            "C:/x",
            "a\\b",
            "./x",
            "../x",
            "a/../b",
            "a//b",
            "a/",
            "a/.",
            "sp ace",
            "tab\t",
            "nul\0x",
            "ünï",
            "a/b/",
            "NUL",
            "nul.md",
            "CON.txt",
            "aux",
            "Prn.x",
            "COM1",
            "com9.md",
            "lpt0",
            "LPT7.log",
            "dir/NUL.md",
            "NUL/x",
            "trailing.",
            "a./b",
        ] {
            assert!(check_path(path).is_err(), "{path:?} was accepted");
        }
        for path in [
            "SKILL.md",
            "bin/check-update",
            "spec/principles/p1-x.md",
            ".hidden",
            "a_b-c.d",
            "console.md",
            "nullable.md",
            "com10.md",
            "auxiliary/x",
        ] {
            assert!(check_path(path).is_ok(), "{path:?} was refused");
        }
    }

    #[test]
    fn an_entry_that_is_not_a_regular_file_is_refused() {
        for flag in [
            b'1', b'2', b'3', b'4', b'5', b'6', b'7', b'x', b'g', b'L', b'K',
        ] {
            let mut entries = valid();
            entries.push(entry("odd", flag, b""));
            let err = read_package(&gzip(&stream(&entries))).expect_err("refused");
            assert!(
                err.contains("not a regular file"),
                "{}: {err}",
                flag as char
            );
        }
    }

    #[test]
    fn a_header_with_a_wrong_checksum_is_refused() {
        let mut entries = valid();
        entries[1][0] = b'z';
        let err = read_package(&gzip(&stream(&entries))).expect_err("refused");
        assert!(err.contains("checksum"), "{err}");
    }

    #[test]
    fn a_path_prefix_is_refused() {
        let mut e = entry("x", b'0', b"x");
        e[345] = b'p';
        let sum: u32 = e[..BLOCK]
            .iter()
            .enumerate()
            .map(|(i, b)| {
                if (148..156).contains(&i) {
                    32
                } else {
                    u32::from(*b)
                }
            })
            .sum();
        e[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        let mut entries = valid();
        entries.push(e);
        let err = read_package(&gzip(&stream(&entries))).expect_err("refused");
        assert!(err.contains("prefix"), "{err}");
    }

    #[test]
    fn repeated_and_nested_paths_are_refused() {
        let mut dup = valid();
        dup.push(entry("a/b.md", b'0', b"again"));
        assert!(
            read_package(&gzip(&stream(&dup)))
                .unwrap_err()
                .contains("twice")
        );

        let mut nested = valid();
        nested.push(entry("a/b.md/c", b'0', b"c"));
        assert!(
            read_package(&gzip(&stream(&nested)))
                .unwrap_err()
                .contains("directory")
        );
    }

    #[test]
    fn skill_md_must_sit_at_the_root_and_name_the_skill() {
        let none = stream(&[entry("sub/SKILL.md", b'0', SKILL_MD)]);
        assert!(read_package(&gzip(&none)).unwrap_err().contains("root"));

        let other = stream(&[entry("SKILL.md", b'0', b"---\nname: other\n---\n")]);
        assert!(read_package(&gzip(&other)).unwrap_err().contains("other"));

        let bare = stream(&[entry("SKILL.md", b'0', b"# no frontmatter\n")]);
        assert!(
            read_package(&gzip(&bare))
                .unwrap_err()
                .contains("frontmatter")
        );
    }

    #[test]
    fn the_frontmatter_name_reads_bare_and_quoted_values_in_the_opening_block_only() {
        for (text, expected) in [
            (
                "---\nname: agent-native-cli\n---\n",
                Some("agent-native-cli"),
            ),
            (
                "---\r\nname: \"agent-native-cli\"\r\n---\r\n",
                Some("agent-native-cli"),
            ),
            (
                "---\nname: 'agent-native-cli'\n---\n",
                Some("agent-native-cli"),
            ),
            ("---\ndescription: x\nname: n\n---\n", Some("n")),
            ("---\ndescription: >-\n  name: nested\n---\n", None),
            ("---\ndescription: x\n---\nname: late\n", None),
            ("name: no-fence\n", None),
        ] {
            assert_eq!(
                frontmatter_name(text.as_bytes()).as_deref(),
                expected,
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_stream_with_more_than_the_file_limit_is_refused() {
        let mut entries = vec![entry("SKILL.md", b'0', SKILL_MD)];
        entries.extend((1..=MAX_FILES).map(|i| entry(&format!("f{i}"), b'0', b"")));
        let err = read_package(&gzip(&stream(&entries))).expect_err("refused");
        assert!(err.contains("more than 512 files"), "{err}");

        entries.pop();
        assert!(read_package(&gzip(&stream(&entries))).is_ok());
    }

    #[test]
    fn a_valid_stream_followed_by_a_long_zero_run_is_refused_by_the_stream_bound() {
        let mut bytes = stream(&valid());
        bytes.resize(bytes.len() + MAX_STREAM_BYTES as usize, 0);
        let err = read_package(&gzip(&bytes)).expect_err("refused");
        assert!(err.contains("more than 16 MiB"), "{err}");
    }

    #[test]
    fn a_stream_that_unpacks_past_the_limit_is_refused() {
        let big = vec![0u8; MAX_UNPACKED_BYTES as usize];
        let mut entries = valid();
        entries.push(entry("big", b'0', &big));
        let err = read_package(&gzip(&stream(&entries))).expect_err("refused");
        assert!(err.contains("more than 16 MiB"), "{err}");

        let mut header_only = entry("big", b'0', b"");
        header_only[124..136].copy_from_slice(b"77777777777\0");
        let sum: u32 = header_only[..BLOCK]
            .iter()
            .enumerate()
            .map(|(i, b)| {
                if (148..156).contains(&i) {
                    32
                } else {
                    u32::from(*b)
                }
            })
            .sum();
        header_only[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        let lie = stream(&[entry("SKILL.md", b'0', SKILL_MD), header_only]);
        assert!(read_package(&gzip(&lie)).is_err());
    }

    #[test]
    fn a_stream_that_is_cut_short_or_has_trailing_data_is_refused() {
        let whole = stream(&valid());
        let mut no_marker = whole.clone();
        no_marker.truncate(no_marker.len() - 2 * BLOCK);
        assert!(
            read_package(&gzip(&no_marker))
                .unwrap_err()
                .contains("end marker")
        );

        let mut cut = whole.clone();
        cut.truncate(BLOCK + 10);
        assert!(read_package(&gzip(&cut)).unwrap_err().contains("cut short"));

        let mut trailing = whole;
        trailing.extend_from_slice(b"extra");
        assert!(
            read_package(&gzip(&trailing))
                .unwrap_err()
                .contains("follows")
        );

        assert!(read_package(b"not gzip").unwrap_err().contains("gzip"));
        let gz = gzip(&stream(&valid()));
        assert!(read_package(&gz[..gz.len() / 2]).is_err());
    }
}
