use alphanumeric_sort::compare_str;
use anyhow::Result;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use zip::ZipArchive;

#[derive(Debug, Clone)]
pub enum ImageEntry {
    /// A path to an image on disk
    File(PathBuf),
    /// An entry in a zip/cbz archive
    ZipEntry { name: String, zip_index: usize },
}

pub struct ArchiveReader {
    pub entries: Vec<ImageEntry>,
    pub temp_dir: Option<PathBuf>,
    pub initial_index: usize,
    pub path: PathBuf,
    pub zip_archive: Option<std::sync::Mutex<ZipArchive<fs::File>>>,
}

impl ArchiveReader {
    /// Load images from a directory or a zip/cbz file
    pub fn new(path: &Path) -> Result<Self> {
        let path_buf = path.to_path_buf();
        if path_buf.is_dir() {
            let entries = Self::load_from_dir(&path_buf, true)?;
            Ok(Self {
                entries,
                temp_dir: None,
                initial_index: 0,
                path: path_buf,
                zip_archive: None,
            })
        } else {
            let ext = path_buf
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_lowercase();
            match ext.as_str() {
                "zip" | "cbz" => {
                    let (entries, archive) = Self::load_from_zip(&path_buf)?;
                    Ok(Self {
                        entries,
                        temp_dir: None,
                        initial_index: 0,
                        path: path_buf,
                        zip_archive: Some(std::sync::Mutex::new(archive)),
                    })
                }
                "rar" | "cbr" | "cb7" | "7z" => {
                    let (entries, temp_dir) = Self::load_from_7z(&path_buf)?;
                    Ok(Self {
                        entries,
                        temp_dir: Some(temp_dir),
                        initial_index: 0,
                        path: path_buf,
                        zip_archive: None,
                    })
                }
                "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp" => {
                    let parent = path_buf.parent().unwrap_or_else(|| Path::new("."));
                    let parent = if parent.as_os_str().is_empty() {
                        Path::new(".")
                    } else {
                        parent
                    };
                    let entries = Self::load_from_dir(parent, false)?;
                    let mut initial_index = 0;
                    for (i, entry) in entries.iter().enumerate() {
                        if let ImageEntry::File(p) = entry {
                            if p.file_name() == path_buf.file_name() {
                                initial_index = i;
                                break;
                            }
                        }
                    }
                    Ok(Self {
                        entries,
                        temp_dir: None,
                        initial_index,
                        path: path_buf,
                        zip_archive: None,
                    })
                }
                _ => Err(anyhow::anyhow!("Unknown file extension")),
            }
        }
    }

    fn load_from_7z(path: &Path) -> Result<(Vec<ImageEntry>, PathBuf)> {
        let temp_dir = std::env::temp_dir().join(format!(
            "benzview-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        ));
        fs::create_dir_all(&temp_dir)?;

        let output = Command::new("7z")
            .arg("x")
            .arg("-y")
            .arg(path)
            .arg(format!("-o{}", temp_dir.display()))
            .output()?;

        if !output.status.success() {
            return Err(anyhow::anyhow!("7z extraction failed"));
        }

        let entries = Self::load_from_dir(&temp_dir, true)?;
        Ok((entries, temp_dir))
    }

    fn sort_weight(s: &str) -> u8 {
        match s.chars().next() {
            Some(c) if c.is_ascii_digit() => 1,
            Some(c) if c.is_alphabetic() => 2,
            _ => 0,
        }
    }

    fn load_from_dir(path: &Path, recursive: bool) -> Result<Vec<ImageEntry>> {
        let mut entries = Vec::new();

        fn walk_dir(dir: &Path, entries: &mut Vec<ImageEntry>, recursive: bool) -> Result<()> {
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                let path = entry.path();
                if path.is_dir() {
                    if recursive {
                        let _ = walk_dir(&path, entries, recursive);
                    }
                } else if path.is_file() {
                    let ext = path
                        .extension()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .trim()
                        .to_lowercase();
                    if ext == "jpg"
                        || ext == "jpeg"
                        || ext == "png"
                        || ext == "webp"
                        || ext == "gif"
                        || ext == "bmp"
                    {
                        entries.push(ImageEntry::File(path));
                    }
                }
            }
            Ok(())
        }

        walk_dir(path, &mut entries, recursive)?;

        // Sort by filename (then full path) with Dolphin order: symbols -> numbers -> letters
        let mut keyed: Vec<(u8, String, String, ImageEntry)> = entries
            .into_iter()
            .map(|e| {
                let (name_key, path_key) = match &e {
                    ImageEntry::File(p) => (
                        p.file_name()
                            .map(|n| n.to_string_lossy().to_lowercase())
                            .unwrap_or_default(),
                        p.to_string_lossy().to_lowercase(),
                    ),
                    _ => (String::new(), String::new()),
                };
                (Self::sort_weight(&name_key), name_key, path_key, e)
            })
            .collect();
        keyed.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| compare_str(&a.1, &b.1))
                .then_with(|| compare_str(&a.2, &b.2))
        });
        entries = keyed.into_iter().map(|(_, _, _, e)| e).collect();

        Ok(entries)
    }

    fn load_from_zip(path: &Path) -> Result<(Vec<ImageEntry>, ZipArchive<fs::File>)> {
        let file = fs::File::open(path)?;
        let mut archive = ZipArchive::new(file)?;
        let mut entries = Vec::new();

        let mut file_names = Vec::new();
        for i in 0..archive.len() {
            let file = archive.by_index(i)?;
            if file.is_file() {
                let name = file.name().to_string();
                // Ignore __MACOSX metadata
                if name.contains("__MACOSX") {
                    continue;
                }
                let filename = name.split('/').next_back().unwrap_or("");
                let ext = std::path::Path::new(filename)
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                if ext == "jpg"
                    || ext == "jpeg"
                    || ext == "png"
                    || ext == "webp"
                    || ext == "gif"
                    || ext == "bmp"
                {
                    file_names.push((i, name));
                }
            }
        }

        // Sort names naturally with Dolphin order: symbols -> numbers -> letters
        file_names.sort_by(|a, b| {
            let name_a =
                a.1.rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(&a.1)
                    .to_lowercase();
            let name_b =
                b.1.rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(&b.1)
                    .to_lowercase();
            Self::sort_weight(&name_a)
                .cmp(&Self::sort_weight(&name_b))
                .then_with(|| compare_str(&name_a, &name_b))
                .then_with(|| compare_str(&a.1.to_lowercase(), &b.1.to_lowercase()))
        });

        for (idx, name) in file_names {
            entries.push(ImageEntry::ZipEntry {
                name,
                zip_index: idx,
            });
        }

        Ok((entries, archive))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn get_entry_name(&self, index: usize) -> Option<String> {
        self.entries.get(index).and_then(|entry| match entry {
            ImageEntry::File(path) => path.file_name().map(|s| s.to_string_lossy().into_owned()),
            ImageEntry::ZipEntry { name, .. } => {
                Some(name.split('/').next_back().unwrap_or(name).to_string())
            }
        })
    }

    pub fn read_entry_bytes(&self, index: usize) -> Result<Vec<u8>> {
        let entry = self
            .entries
            .get(index)
            .ok_or_else(|| anyhow::anyhow!("Index out of bounds"))?;
        match entry {
            ImageEntry::File(path) => Ok(fs::read(path)?),
            ImageEntry::ZipEntry { zip_index, .. } => {
                let mut archive = self
                    .zip_archive
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("No zip archive loaded"))?
                    .lock()
                    .unwrap();
                let mut file = archive.by_index(*zip_index)?;
                let mut buffer = Vec::new();
                file.read_to_end(&mut buffer)?;
                Ok(buffer)
            }
        }
    }
}

fn make_writable_recursive(path: &std::path::Path) {
    if let Ok(meta) = fs::metadata(path) {
        let mut perms = meta.permissions();
        if perms.readonly() {
            perms.set_readonly(false);
            let _ = fs::set_permissions(path, perms);
        }
    }
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            make_writable_recursive(&entry.path());
        }
    }
}

impl Drop for ArchiveReader {
    fn drop(&mut self) {
        if let Some(temp_dir) = &self.temp_dir {
            make_writable_recursive(temp_dir);
            let _ = fs::remove_dir_all(temp_dir);
        }
    }
}
