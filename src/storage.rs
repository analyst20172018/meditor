use base64::{Engine, engine::general_purpose::STANDARD};
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::ops::Range;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use tempfile::NamedTempFile;

const BOM: &[u8] = b"\xEF\xBB\xBF";
const MAX_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_PIXELS: usize = 32 * 1024 * 1024;
type Hash = [u8; 32];
type BytePatch = (Range<usize>, String);

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct TextPatch {
    pub start: usize,
    pub remove: usize,
    pub insert: String,
}

#[derive(Default, Deserialize)]
pub struct SaveHistory {
    #[serde(default)]
    pub undo: Vec<TextPatch>,
    #[serde(default)]
    pub redo: Vec<TextPatch>,
}

#[derive(Serialize)]
pub struct SaveRebase {
    pub current: Vec<TextPatch>,
    pub undo: Vec<Vec<TextPatch>>,
    pub redo: Vec<Vec<TextPatch>>,
}

#[derive(Serialize)]
pub struct SaveResult {
    pub source: String,
    pub rebase: Option<SaveRebase>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct DiskVersion {
    contents: Hash,
    identity: Option<(u64, u128)>,
}

#[derive(Default)]
pub struct Storage {
    path: Option<PathBuf>,
    saved: Option<DiskVersion>,
    bom: bool,
    // Keep imported bytes independent of both the source file and the current undo position.
    imports: HashMap<PathBuf, Arc<NamedTempFile>>,
    parent_images: HashSet<PathBuf>,
}

impl Storage {
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn open(&mut self, path: &Path) -> Result<String, String> {
        let path = document_path(path)?;
        let mut file = File::open(&path).map_err(|e| file_error(&path, e))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)
            .map_err(|e| file_error(&path, e))?;
        let bom = bytes.starts_with(BOM);
        let text = std::str::from_utf8(bytes.strip_prefix(BOM).unwrap_or(&bytes))
            .map_err(|_| format!("{} is not a UTF-8 Markdown file.", path.display()))?;
        *self = Self {
            path: Some(path),
            saved: Some(DiskVersion {
                contents: Sha256::digest(&bytes).into(),
                identity: file_identity(&file),
            }),
            bom,
            imports: HashMap::new(),
            parent_images: approved_parent_images(text),
        };
        Ok(text.to_owned())
    }

    pub fn import_image(&mut self, path: &Path) -> Result<String, String> {
        let bytes = read_image(path)?;
        let extension = image_extension(&bytes)?;
        let digest = Sha256::digest(&bytes);
        let suggested = managed_name(&digest, extension, 0);
        let existing = self.path().and_then(Path::parent).and_then(|base| {
            let canonical = path.canonicalize().ok()?;
            let relative = canonical.strip_prefix(base).ok()?;
            let reference = encode_path(relative)?;
            let local = relative_path(&reference)?;
            let spelling = safe_asset_path(base, &local, false).ok()?;
            (spelling == canonical).then_some(local)
        });
        let mut relative = existing.unwrap_or(suggested.clone());
        if let Some(previous) = self.imports.get(&relative) {
            if file_hash(previous.path()).map_err(|e| e.to_string())? == digest[..] {
                return encode_path(&relative).ok_or_else(|| "Unsupported image filename.".into());
            }
            relative = suggested;
        }
        let mut staged = NamedTempFile::new().map_err(|e| e.to_string())?;
        staged.write_all(&bytes).map_err(|e| e.to_string())?;
        self.imports.insert(relative.clone(), Arc::new(staged));
        encode_path(&relative).ok_or_else(|| "Unsupported image filename.".into())
    }

    pub fn image_url(&self, reference: &str) -> Option<String> {
        let relative = relative_path(reference)?;
        let bytes = if let Some(staged) = self.imports.get(&relative) {
            read_image(staged.path()).ok()?
        } else {
            let path = self.existing_image(&relative)?;
            read_image(&path).ok()?
        };
        let mime = if image_extension(&bytes).ok()? == "png" {
            "png"
        } else {
            "jpeg"
        };
        Some(format!(
            "data:image/{mime};base64,{}",
            STANDARD.encode(bytes)
        ))
    }

    fn existing_image(&self, relative: &Path) -> Option<PathBuf> {
        let mut base = self.path()?.parent()?;
        if !is_local_volume(base) {
            return None;
        }
        let mut tail = relative;
        if relative.starts_with("..") {
            if !self.parent_images.contains(relative) {
                return None;
            }
            while let Ok(rest) = tail.strip_prefix("..") {
                base = base.parent()?;
                tail = rest;
            }
        }
        safe_asset_path(base, tail, false).ok()
    }

    /// Returns the exact committed Markdown (excluding any UTF-8 BOM). The host
    /// must install it after success because an asset collision can change a URL.
    pub fn save(&mut self, path: &Path, source: &str) -> Result<String, String> {
        self.save_with_history(path, source, &SaveHistory::default())
            .map(|r| r.source)
    }

    pub fn save_with_history(
        &mut self,
        path: &Path,
        source: &str,
        history: &SaveHistory,
    ) -> Result<SaveResult, String> {
        let target = document_path(path)?;
        let destination = target.parent().unwrap();
        let same_target = self.path() == Some(target.as_path());
        let expected = disk_version(&target)?;
        if same_target && expected != self.saved {
            return Err(conflict(&target));
        }
        let mut plan = AssetPlan::new(self, &target);
        let patches = plan.rewrite(source, true)?;
        let mut committed = source.to_owned();
        for (span, value) in patches.iter().rev() {
            committed.replace_range(span.clone(), value);
        }
        let mut rebase = None;
        if plan.changed_base || !patches.is_empty() {
            let current = utf16_patches(source, patches)?;
            let undo = plan.history_patches(source, &history.undo)?;
            let redo = plan.history_patches(source, &history.redo)?;
            if !current.is_empty() || undo.iter().chain(&redo).any(|p| !p.is_empty()) {
                rebase = Some(SaveRebase {
                    current,
                    undo,
                    redo,
                });
            }
        }
        let AssetPlan { retained, .. } = plan;
        let mut staged = NamedTempFile::new_in(destination).map_err(|e| file_error(&target, e))?;
        if self.bom {
            staged.write_all(BOM).map_err(|e| file_error(&target, e))?;
        }
        staged
            .write_all(committed.as_bytes())
            .map_err(|e| file_error(&target, e))?;
        staged
            .as_file()
            .sync_all()
            .map_err(|e| file_error(&target, e))?;
        let committed_hash = file_hash(staged.path()).map_err(|e| file_error(&target, e))?;
        if disk_version(&target)? != expected {
            return Err(conflict(&target));
        }
        if let Some(previous) = expected {
            replace_existing(staged, &target, previous.contents, committed_hash)?;
        } else {
            staged
                .persist_noclobber(&target)
                .map_err(|e| file_error(&target, e.error))?;
        }
        let published = disk_version(&target)?
            .filter(|v| v.contents == committed_hash)
            .ok_or_else(|| conflict(&target))?;
        if self.path().and_then(Path::parent) != Some(destination) {
            self.parent_images.clear();
        }
        self.parent_images
            .extend(approved_parent_images(&committed));
        self.path = Some(target);
        self.saved = Some(published);
        self.imports.extend(retained);
        Ok(SaveResult {
            source: committed,
            rebase,
        })
    }
}

struct AssetPlan<'a> {
    storage: &'a Storage,
    target: &'a Path,
    changed_base: bool,
    paths: HashMap<PathBuf, Option<PathBuf>>,
    retained: HashMap<PathBuf, Arc<NamedTempFile>>,
    reserved: HashMap<PathBuf, Hash>,
}

impl<'a> AssetPlan<'a> {
    fn new(storage: &'a Storage, target: &'a Path) -> Self {
        Self {
            storage,
            target,
            changed_base: storage.path().and_then(Path::parent) != target.parent(),
            paths: HashMap::new(),
            retained: HashMap::new(),
            reserved: HashMap::new(),
        }
    }

    fn plan_path(&mut self, relative: &Path, publish: bool) -> Result<Option<PathBuf>, String> {
        if let Some(result) = self.paths.get(relative) {
            return Ok(result.clone());
        }
        let prior = self.storage.imports.get(relative).cloned();
        let bytes = if let Some(file) = &prior {
            read_image(file.path())?
        } else if self.changed_base {
            let Some(original) = self
                .storage
                .existing_image(relative)
                .filter(|p| p.is_file())
            else {
                self.paths.insert(relative.to_owned(), None);
                return Ok(None);
            };
            let bytes = read_image(&original)?;
            if image_extension(&bytes).is_err() {
                self.paths.insert(relative.to_owned(), None);
                return Ok(None);
            }
            bytes
        } else {
            self.paths.insert(relative.to_owned(), None);
            return Ok(None);
        };
        let digest: Hash = Sha256::digest(&bytes).into();
        let new_path = place_asset(
            self.target,
            relative,
            &bytes,
            digest,
            publish,
            &self.reserved,
        )?;
        self.reserved.insert(new_path.clone(), digest);
        if let Some(file) = prior {
            self.retained.insert(new_path.clone(), file);
        } else if !publish {
            // Only a historical state references this image. Retain redo bytes
            // inside session storage until the restored state is actually saved.
            let mut staged = NamedTempFile::new().map_err(|e| e.to_string())?;
            staged.write_all(&bytes).map_err(|e| e.to_string())?;
            self.retained.insert(new_path.clone(), Arc::new(staged));
        }
        self.paths
            .insert(relative.to_owned(), Some(new_path.clone()));
        Ok(Some(new_path))
    }

    fn rewrite(&mut self, source: &str, publish: bool) -> Result<Vec<BytePatch>, String> {
        let mut patches = Vec::new();
        if !source.contains("![") {
            return Ok(patches);
        }
        for (event, range) in markdown_parser(source).into_offset_iter() {
            let Event::Start(Tag::Image {
                dest_url,
                link_type,
                title,
                ..
            }) = event
            else {
                continue;
            };
            let Some(relative) = relative_path(&dest_url) else {
                continue;
            };
            if let Some(new_path) = self.plan_path(&relative, publish)?
                && new_path != relative
            {
                let url = encode_path(&new_path).ok_or("Unsupported image filename.")?;
                patches.push(image_replacement(source, range, link_type, &title, &url)?);
            }
        }
        patches.sort_by_key(|(span, _)| span.start);
        if patches.windows(2).any(|p| p[0].0.end > p[1].0.start) {
            return Err("The image references overlap. The original guide is intact.".into());
        }
        Ok(patches)
    }

    fn history_patches(
        &mut self,
        source: &str,
        edits: &[TextPatch],
    ) -> Result<Vec<Vec<TextPatch>>, String> {
        let mut snapshot = source.to_owned();
        let mut result = Vec::with_capacity(edits.len());
        for edit in edits {
            edit.apply(&mut snapshot)?;
            let patches = self.rewrite(&snapshot, false)?;
            result.push(utf16_patches(&snapshot, patches)?);
        }
        Ok(result)
    }
}

impl TextPatch {
    fn apply(&self, source: &mut String) -> Result<(), String> {
        let byte_at = |text: &str, units: usize| {
            let mut position = 0;
            for (byte, ch) in text.char_indices() {
                if position == units {
                    return Some(byte);
                }
                position += ch.len_utf16();
                if position > units {
                    return None;
                }
            }
            (units == position).then_some(text.len())
        };
        let invalid = "The editor history changed. Retry saving the guide.";
        let start = byte_at(source, self.start).ok_or(invalid)?;
        let removed = byte_at(&source[start..], self.remove).ok_or(invalid)?;
        source.replace_range(start..start + removed, &self.insert);
        Ok(())
    }
}

fn utf16_patches(source: &str, patches: Vec<BytePatch>) -> Result<Vec<TextPatch>, String> {
    let mut previous_byte = 0;
    let mut units = 0;
    let mut converted = Vec::with_capacity(patches.len());
    for (span, insert) in patches {
        let skipped = source
            .get(previous_byte..span.start)
            .ok_or("Invalid image edit range.")?;
        units += skipped.encode_utf16().count();
        let remove = source[span.clone()].encode_utf16().count();
        converted.push(TextPatch {
            start: units,
            remove,
            insert,
        });
        previous_byte = span.end;
        units += remove;
    }
    Ok(converted)
}

fn markdown_parser(source: &str) -> Parser<'_> {
    Parser::new_ext(
        source,
        Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH,
    )
}

fn approved_parent_images(source: &str) -> HashSet<PathBuf> {
    markdown_parser(source)
        .filter_map(|event| {
            let Event::Start(Tag::Image { dest_url, .. }) = event else {
                return None;
            };
            let path = relative_path(&dest_url)?;
            let extension = path.extension()?.to_str()?;
            (path.starts_with("..")
                && ["png", "jpg", "jpeg"]
                    .iter()
                    .any(|ext| extension.eq_ignore_ascii_case(ext)))
            .then_some(path)
        })
        .collect()
}

#[cfg(windows)]
fn is_local_volume(path: &Path) -> bool {
    use std::path::Prefix;
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let (Prefix::Disk(drive) | Prefix::VerbatimDisk(drive)) = prefix.kind() else {
        return false;
    };
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    let root = [u16::from(drive), u16::from(b':'), u16::from(b'\\'), 0];
    // Removable, fixed, optical and RAM disks are local. Mapped network drives
    // have a drive letter but still require network access to open an image.
    matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 5 | 6)
}

#[cfg(not(windows))]
fn is_local_volume(_: &Path) -> bool {
    true
}

fn document_path(path: &Path) -> Result<PathBuf, String> {
    let path = std::path::absolute(path).map_err(|e| file_error(path, e))?;
    match fs::canonicalize(&path) {
        Ok(existing) => return Ok(existing),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(file_error(&path, e)),
    }
    let name = path.file_name().ok_or("Choose a Markdown filename.")?;
    Ok(path
        .parent()
        .ok_or("Choose a document folder.")?
        .canonicalize()
        .map_err(|e| file_error(&path, e))?
        .join(name))
}

fn file_error(path: &Path, error: impl std::fmt::Display) -> String {
    format!("{}: {error}", path.display())
}

fn conflict(path: &Path) -> String {
    format!(
        "{} changed on disk. Save As to keep your edits, or reopen the file.",
        path.display()
    )
}

fn file_hash(path: &Path) -> io::Result<Hash> {
    let mut hash = Sha256::new();
    io::copy(&mut File::open(path)?, &mut hash)?;
    Ok(hash.finalize().into())
}

#[cfg(windows)]
fn file_identity(file: &File) -> Option<(u64, u128)> {
    use std::os::windows::io::AsRawHandle;
    #[repr(C)]
    struct FileIdInfo {
        volume: u64,
        id: [u8; 16],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandleEx(
            handle: std::os::windows::io::RawHandle,
            class: i32,
            result: *mut std::ffi::c_void,
            size: u32,
        ) -> i32;
    }
    let mut info = FileIdInfo {
        volume: 0,
        id: [0; 16],
    };
    // FileIdInfo (18) writes a FILE_ID_INFO to this buffer on supported volumes.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            18,
            std::ptr::from_mut(&mut info).cast(),
            size_of::<FileIdInfo>() as u32,
        )
    };
    (ok != 0).then_some((info.volume, u128::from_le_bytes(info.id)))
}

#[cfg(unix)]
fn file_identity(file: &File) -> Option<(u64, u128)> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata().ok()?;
    Some((meta.dev(), meta.ino().into()))
}

fn disk_version(path: &Path) -> Result<Option<DiskVersion>, String> {
    match File::open(path) {
        Ok(mut file) => {
            let mut digest = Sha256::new();
            io::copy(&mut file, &mut digest).map_err(|e| file_error(path, e))?;
            Ok(Some(DiskVersion {
                contents: digest.finalize().into(),
                identity: file_identity(&file),
            }))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(file_error(path, e)),
    }
}

fn disk_contents(path: &Path) -> Result<Option<Hash>, String> {
    disk_version(path).map(|version| version.map(|v| v.contents))
}

fn read_image(path: &Path) -> Result<Vec<u8>, String> {
    let file = File::open(path).map_err(|e| file_error(path, e))?;
    let mut bytes = Vec::new();
    file.take(MAX_IMAGE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| file_error(path, e))?;
    if bytes.len() as u64 > MAX_IMAGE_BYTES {
        return Err(file_error(path, "image exceeds 32 MiB"));
    }
    Ok(bytes)
}

fn image_extension(bytes: &[u8]) -> Result<&'static str, String> {
    let extension = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        "jpg"
    } else {
        return Err("Choose a PNG or JPEG image.".into());
    };
    let size = imagesize::blob_size(bytes).map_err(|_| "The image header is damaged.")?;
    if size.width == 0 || size.height == 0 || size.width.saturating_mul(size.height) > MAX_PIXELS {
        return Err("The image exceeds the supported dimensions.".into());
    }
    Ok(extension)
}

fn managed_name(hash: &[u8], extension: &str, collision: usize) -> PathBuf {
    let prefix = hash[..12]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let suffix = if collision == 0 {
        String::new()
    } else {
        format!("-{collision}")
    };
    Path::new("assets").join(format!("{prefix}{suffix}.{extension}"))
}

// Markdown URLs are portable slash-separated UTF-8. Decode before checking
// components so encoded "..", drive names, alternate streams, and UNC paths fail closed.
fn relative_path(reference: &str) -> Option<PathBuf> {
    if reference.is_empty() || reference.starts_with('/') || reference.contains(['?', '#', '\\']) {
        return None;
    }
    let mut decoded = Vec::new();
    let mut chars = reference.as_bytes().iter().copied();
    while let Some(c) = chars.next() {
        if c == b'%' {
            let digits = [chars.next()?, chars.next()?];
            decoded.push(u8::from_str_radix(std::str::from_utf8(&digits).ok()?, 16).ok()?);
        } else {
            decoded.push(c);
        }
    }
    let decoded = std::str::from_utf8(&decoded).ok()?;
    let mut path = PathBuf::new();
    for part in decoded.split('/') {
        if part == "." {
            continue;
        }
        if part == ".." {
            if matches!(path.components().next_back(), Some(Component::Normal(_))) {
                path.pop();
            } else {
                path.push("..");
            }
            continue;
        }
        if part.is_empty()
            || part.ends_with(['.', ' '])
            || part
                .chars()
                .any(|c| c.is_control() || "<>:\"\\|?*".contains(c))
        {
            return None;
        }
        let stem = part.split('.').next()?.to_ascii_uppercase();
        if matches!(
            stem.as_str(),
            "CON" | "NUL" | "AUX" | "PRN" | "CONIN$" | "CONOUT$"
        ) || (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem[3..].chars().count() == 1
            && stem[3..]
                .chars()
                .all(|c| c.is_ascii_digit() || "¹²³".contains(c))
        {
            return None;
        }
        path.push(part);
    }
    (!path.as_os_str().is_empty()).then_some(path)
}

fn encode_path(path: &Path) -> Option<String> {
    let mut parts = Vec::new();
    for part in path.components() {
        let Component::Normal(part) = part else {
            return None;
        };
        let mut encoded = String::new();
        for byte in part.to_str()?.bytes() {
            if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
                encoded.push(byte as char);
            } else {
                encoded.push_str(&format!("%{byte:02X}"));
            }
        }
        parts.push(encoded);
    }
    Some(parts.join("/"))
}

fn redirected(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn safe_asset_path(base: &Path, relative: &Path, create_dirs: bool) -> Result<PathBuf, String> {
    let mut full = base.to_owned();
    let mut parts = relative.components().peekable();
    while let Some(part) = parts.next() {
        let Component::Normal(part) = part else {
            return Err("Invalid local image path.".into());
        };
        full.push(part);
        match fs::symlink_metadata(&full) {
            Ok(meta) if redirected(&meta) => {
                return Err(file_error(&full, "redirected image path"));
            }
            Ok(_) => {}
            Err(e)
                if e.kind() == io::ErrorKind::NotFound && create_dirs && parts.peek().is_some() =>
            {
                fs::create_dir(&full).map_err(|e| file_error(&full, e))?;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(file_error(&full, e)),
        }
    }
    Ok(full)
}

fn place_asset(
    document: &Path,
    preferred: &Path,
    bytes: &[u8],
    hash: Hash,
    publish: bool,
    reserved: &HashMap<PathBuf, Hash>,
) -> Result<PathBuf, String> {
    let extension = image_extension(bytes)?;
    let mut relative = if preferred.starts_with("..") {
        managed_name(&hash, extension, 0)
    } else {
        preferred.to_owned()
    };
    let mut collision = 0;
    loop {
        let path = safe_asset_path(document.parent().unwrap(), &relative, publish)?;
        if path != document && reserved.get(&relative).is_none_or(|found| *found == hash) {
            match disk_contents(&path)? {
                Some(found) if found == hash => return Ok(relative),
                None => {
                    if !publish {
                        return Ok(relative);
                    }
                    let mut staged = NamedTempFile::new_in(path.parent().unwrap())
                        .map_err(|e| file_error(&path, e))?;
                    staged
                        .write_all(bytes)
                        .and_then(|_| staged.as_file().sync_all())
                        .map_err(|e| file_error(&path, e))?;
                    match staged.persist_noclobber(&path) {
                        Ok(_) => return Ok(relative),
                        Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => continue,
                        Err(e) => return Err(file_error(&path, e.error)),
                    }
                }
                _ => {}
            }
        }
        relative = managed_name(&hash, extension, collision);
        collision += 1;
    }
}

// Keep the original label, title and surrounding prose. When a reference-style
// image needs a different path, detach that use so shared link definitions survive.
fn image_replacement(
    source: &str,
    span: Range<usize>,
    kind: LinkType,
    title: &str,
    url: &str,
) -> Result<(Range<usize>, String), String> {
    let markup = &source[span.clone()];
    let bytes = markup.as_bytes();
    let malformed =
        || "Couldn't locate the image destination. The guide was not replaced.".to_owned();
    if !bytes.starts_with(b"![") {
        return Err(malformed());
    }
    let mut pos = 2;
    let mut depth = 1;
    while pos < bytes.len() && depth > 0 {
        match bytes[pos] {
            b'\\' => {
                pos += 2;
                continue;
            }
            b'[' => depth += 1,
            b']' => depth -= 1,
            b'`' => {
                let begin = pos;
                while bytes.get(pos) == Some(&b'`') {
                    pos += 1;
                }
                let ticks = pos - begin;
                let mut next = pos;
                while next < bytes.len() {
                    if bytes[next] != b'`' {
                        next += 1;
                        continue;
                    }
                    let start = next;
                    while bytes.get(next) == Some(&b'`') {
                        next += 1;
                    }
                    if next - start == ticks {
                        pos = next;
                        break;
                    }
                }
                continue;
            }
            _ => {}
        }
        pos += 1;
    }
    if depth != 0 {
        return Err(malformed());
    }
    if kind != LinkType::Inline {
        let title = if title.is_empty() {
            String::new()
        } else {
            format!(" \"{}\"", title.replace('\\', "\\\\").replace('"', "\\\""))
        };
        return Ok((span.start + pos..span.end, format!("({url}{title})")));
    }
    if bytes.get(pos) != Some(&b'(') {
        return Err(malformed());
    }
    pos += 1;
    while bytes.get(pos).is_some_and(u8::is_ascii_whitespace) {
        pos += 1;
    }
    let angle = bytes.get(pos) == Some(&b'<');
    if angle {
        pos += 1;
    }
    let begin = pos;
    let mut parentheses = 0;
    while pos < bytes.len() {
        match bytes[pos] {
            b'\\' => {
                pos += 2;
                continue;
            }
            b'>' if angle => break,
            b'(' if !angle => parentheses += 1,
            b')' if !angle && parentheses == 0 => break,
            b')' if !angle => parentheses -= 1,
            c if !angle && c.is_ascii_whitespace() => break,
            _ => {}
        }
        pos += 1;
    }
    if pos >= bytes.len() {
        return Err(malformed());
    }
    Ok((span.start + begin..span.start + pos, url.to_owned()))
}

fn replace_existing(
    staged: NamedTempFile,
    target: &Path,
    previous: Hash,
    committed: Hash,
) -> Result<(), String> {
    let recovery = tempfile::Builder::new()
        .prefix(".meditor-save-")
        .tempdir_in(target.parent().unwrap())
        .map_err(|e| file_error(target, e))?;
    let backup = recovery.path().join("previous.md");
    let replacement = recovery.path().join("replacement.md");
    drop(
        staged
            .persist_noclobber(&replacement)
            .map_err(|e| file_error(target, e.error))?,
    );
    if let Err(error) = platform_replace(target, &replacement, &backup) {
        // ReplaceFileW may have moved the old file to the backup on an error.
        if disk_contents(target) == Ok(Some(previous)) && !backup.exists() {
            return Err(file_error(target, error));
        }
        if disk_contents(target) == Ok(None) && disk_contents(&backup) == Ok(Some(previous)) {
            // A hard link only creates a missing name. Never overwrite an external writer.
            if fs::hard_link(&backup, target).is_ok() {
                return Err(file_error(target, error));
            }
        }
        return Err(format!(
            "{}. Recovery files: {}",
            file_error(target, error),
            recovery.keep().display()
        ));
    }
    if disk_contents(&backup) != Ok(Some(previous)) || disk_contents(target) != Ok(Some(committed))
    {
        return Err(format!(
            "{} changed during publication. Recovery files: {}",
            target.display(),
            recovery.keep().display()
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn platform_replace(target: &Path, replacement: &Path, backup: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn ReplaceFileW(
            target: *const u16,
            replacement: *const u16,
            backup: *const u16,
            flags: u32,
            exclude: *mut std::ffi::c_void,
            reserved: *mut std::ffi::c_void,
        ) -> i32;
    }
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>()
    };
    let (a, b, c) = (wide(target), wide(replacement), wide(backup));
    // All three NUL-terminated buffers outlive this synchronous Win32 call.
    let success = unsafe {
        ReplaceFileW(
            a.as_ptr(),
            b.as_ptr(),
            c.as_ptr(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if success == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn platform_replace(target: &Path, replacement: &Path, backup: &Path) -> io::Result<()> {
    fs::hard_link(target, backup)?;
    fs::rename(replacement, target)
}

#[cfg(test)]
mod tests {
    use super::*;
    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aAyoAAAAASUVORK5CYII=";

    #[test]
    fn saves_utf8_verbatim_and_preserves_state_after_failed_open() {
        let dir = tempfile::tempdir().unwrap();
        let guide = dir.path().join("guide.md");
        let wrong = dir.path().join("wrong.md");
        let text = "## Café\r\n\n:custom[here]\r\n[ref]: ./x";
        fs::write(&guide, [BOM, text.as_bytes()].concat()).unwrap();
        fs::write(&wrong, [0xff, 0xfe, 0]).unwrap();
        let mut storage = Storage::default();
        assert_eq!(storage.open(&guide).unwrap(), text);
        assert!(storage.open(&wrong).is_err());
        assert_eq!(storage.save(&guide, text).unwrap(), text);
        assert_eq!(fs::read(&guide).unwrap(), [BOM, text.as_bytes()].concat());
        fs::write(&guide, "someone else").unwrap();
        assert!(storage.save(&guide, "my work").is_err());
        assert_eq!(fs::read_to_string(&guide).unwrap(), "someone else");
        let other = dir.path().join("other.md");
        assert_eq!(storage.save(&other, "my work").unwrap(), "my work");
    }

    #[test]
    fn retains_removed_import_and_only_publishes_used_images() {
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("original.png");
        let bundle = dir.path().join("bundle");
        fs::create_dir(&bundle).unwrap();
        let bytes = STANDARD.decode(PNG).unwrap();
        fs::write(&image, &bytes).unwrap();
        let mut storage = Storage::default();
        let url = storage.import_image(&image).unwrap();
        fs::remove_file(&image).unwrap();
        let target = bundle.join("guide.md");
        storage.save(&target, "undo").unwrap();
        assert!(!bundle.join(&url).exists());
        let source = format!("![Folder]({url})");
        assert!(storage.image_url(&url).unwrap().ends_with(PNG));
        assert_eq!(storage.save(&target, &source).unwrap(), source);
        assert_eq!(fs::read(bundle.join(&url)).unwrap(), bytes);
    }

    #[test]
    fn save_as_preserves_source_and_resolves_collisions_for_inline_and_shared_references() {
        let dir = tempfile::tempdir().unwrap();
        let other = dir.path().join("other");
        fs::create_dir(&other).unwrap();
        fs::write(
            dir.path().join("one pic.png"),
            STANDARD.decode(PNG).unwrap(),
        )
        .unwrap();
        fs::write(other.join("one pic.png"), b"keep existing").unwrap();
        let guide = dir.path().join("guide.md");
        let source = "![one](<one pic.png>  'title')\r\n![two][image] [link][image]\r\n\r\n[image]: <one pic.png> \"ref title\"\r\n![broken](missing.png)";
        fs::write(&guide, source).unwrap();
        let mut storage = Storage::default();
        storage.open(&guide).unwrap();
        let result = storage.save(&other.join("copy.md"), source).unwrap();
        assert!(result.starts_with("![one](<assets/"));
        assert!(result.contains(">  'title')\r\n![two](assets/"));
        assert!(result.contains("\"ref title\") [link][image]\r\n\r\n[image]: <one pic.png>"));
        assert!(result.ends_with("![broken](missing.png)"));
        assert_eq!(
            fs::read(other.join("one pic.png")).unwrap(),
            b"keep existing"
        );
        assert_eq!(fs::read_to_string(&guide).unwrap(), source);
        assert_eq!(fs::read_dir(other.join("assets")).unwrap().count(), 1);
    }

    #[test]
    fn image_reads_only_local_images_below_document() {
        let dir = tempfile::tempdir().unwrap();
        let guide = dir.path().join("guide.md");
        fs::write(&guide, "").unwrap();
        fs::write(dir.path().join("a pic.png"), STANDARD.decode(PNG).unwrap()).unwrap();
        let mut storage = Storage::default();
        storage.open(&guide).unwrap();
        assert!(storage.image_url("a%20pic.png").is_some());
        assert_eq!(
            storage.import_image(&dir.path().join("a pic.png")).unwrap(),
            "a%20pic.png"
        );
        for invalid in [
            "https://example.com/a.png",
            "C:/a.png",
            "../a.png",
            "%2e%2e/a.png",
            "\\\\host\\share",
            "NUL.png",
            "a.png:secret",
            "/x",
        ] {
            assert!(storage.image_url(invalid).is_none());
        }
    }

    #[test]
    fn existing_image_collision_rewrites_only_the_intended_image() {
        let dir = tempfile::tempdir().unwrap();
        let guide = dir.path().join("guide.md");
        let image = dir.path().join("screen.png");
        fs::write(&guide, "old").unwrap();
        fs::write(&image, STANDARD.decode(PNG).unwrap()).unwrap();
        let mut storage = Storage::default();
        storage.open(&guide).unwrap();
        assert_eq!(storage.import_image(&image).unwrap(), "screen.png");
        fs::write(&image, "changed by another app").unwrap();
        let source = "![foo](screen.png)\n\n`![foo](screen.png)`\n";
        let committed = storage.save(&guide, source).unwrap();
        assert!(committed.starts_with("![foo](assets/"));
        assert!(committed.ends_with("\n\n`![foo](screen.png)`\n"));
        assert_eq!(
            fs::read_to_string(&image).unwrap(),
            "changed by another app"
        );
        assert_eq!(storage.save(&guide, &committed).unwrap(), committed);
    }

    #[test]
    fn parent_image_is_bound_to_authored_markdown_and_history_survives_move() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("original");
        let moved = dir.path().join("moved");
        fs::create_dir(&original).unwrap();
        fs::create_dir(&moved).unwrap();
        let bytes = STANDARD.decode(PNG).unwrap();
        fs::write(dir.path().join("screen.png"), &bytes).unwrap();
        fs::write(dir.path().join("unmentioned.png"), &bytes).unwrap();
        let old = "📝 ![setup](../screen.png)";
        let current = "📝 ";
        let mut storage = Storage::default();
        let guide = original.join("guide.md");
        fs::write(&guide, old).unwrap();
        storage.open(&guide).unwrap();
        assert!(storage.image_url("../screen.png").is_some());
        assert!(storage.image_url("../unmentioned.png").is_none());
        assert_eq!(storage.save(&guide, old).unwrap(), old);
        assert_eq!(storage.save(&guide, current).unwrap(), current);
        let restore = TextPatch {
            start: 3,
            remove: 0,
            insert: "![setup](../screen.png)".into(),
        };
        let history = SaveHistory {
            undo: vec![restore.clone()],
            redo: Vec::new(),
        };
        let moved_guide = moved.join("guide.md");
        let receipt = storage
            .save_with_history(&moved_guide, current, &history)
            .unwrap();
        assert_eq!(receipt.source, current);
        assert!(
            !moved.join("assets").exists(),
            "history-only assets must stay private"
        );
        fs::remove_file(dir.path().join("screen.png")).unwrap();
        let rebased = receipt.rebase.unwrap().undo.remove(0);
        let mut restored = current.to_owned();
        restore.apply(&mut restored).unwrap();
        for edit in rebased.iter().rev() {
            edit.apply(&mut restored).unwrap();
        }
        assert!(restored.starts_with("📝 ![setup](assets/"));
        let destination = restored.split_once("](").unwrap().1.trim_end_matches(')');
        assert!(storage.image_url(destination).unwrap().ends_with(PNG));
        assert_eq!(storage.save(&moved_guide, &restored).unwrap(), restored);
        assert_eq!(fs::read(moved.join(destination)).unwrap(), bytes);
    }

    #[test]
    fn save_as_relocates_present_parent_image_and_preserves_its_reference_definition() {
        let root = tempfile::tempdir().unwrap();
        let old_folder = root.path().join("guides");
        let new_folder = root.path().join("export");
        fs::create_dir(&old_folder).unwrap();
        fs::create_dir(&new_folder).unwrap();
        fs::write(root.path().join("圖.png"), STANDARD.decode(PNG).unwrap()).unwrap();
        let guide = old_folder.join("guide.md");
        let original = "![Picture][p]\n\n[p]: ../%E5%9C%96.png\n";
        fs::write(&guide, original).unwrap();
        let mut storage = Storage::default();
        storage.open(&guide).unwrap();
        let moved = storage
            .save_with_history(
                &new_folder.join("guide.md"),
                original,
                &SaveHistory::default(),
            )
            .unwrap();
        let mut mapped = original.to_owned();
        for patch in moved.rebase.unwrap().current.iter().rev() {
            patch.apply(&mut mapped).unwrap();
        }
        assert_eq!(moved.source, mapped);
        assert!(mapped.starts_with("![Picture](assets/"));
        assert!(mapped.ends_with("\n\n[p]: ../%E5%9C%96.png\n"));
    }

    #[cfg(windows)]
    #[test]
    fn locked_destination_keeps_the_guide_and_supports_retry() {
        use std::fs::OpenOptions;
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let guide = dir.path().join("guide.md");
        fs::write(&guide, "first").unwrap();
        let mut storage = Storage::default();
        storage.open(&guide).unwrap();
        // Share reads while denying deletion, so the final replacement fails.
        let lock = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&guide)
            .unwrap();
        assert!(storage.save(&guide, "second").is_err());
        assert_eq!(fs::read_to_string(&guide).unwrap(), "first");
        drop(lock);
        assert_eq!(storage.save(&guide, "second").unwrap(), "second");
        assert_eq!(fs::read_to_string(&guide).unwrap(), "second");
    }
}
