use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use tar::{Archive as TarArchive, Builder as TarBuilder};
use zip::{ZipArchive, ZipWriter};
use zip::write::SimpleFileOptions;

use crate::models::file_explorer_models::FileExplorerItem;

pub struct FileExplorerService;

impl FileExplorerService {
    // ==========================================
    // Local Filesystem Operations
    // ==========================================

    pub fn list_local(dir_path: &Path, filter: &str) -> std::io::Result<Vec<FileExplorerItem>> {
        let target_dir = if dir_path.is_dir() {
            dir_path.to_path_buf()
        } else {
            std::env::current_dir()?
        };

        let mut items = Vec::new();
        let filter_lower = filter.trim().to_ascii_lowercase();

        let entries = fs::read_dir(&target_dir)?;
        for entry in entries.flatten() {
            let path = entry.path();
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();

            if name.is_empty() {
                continue;
            }

            if !filter_lower.is_empty() && !name.to_ascii_lowercase().contains(&filter_lower) {
                continue;
            }

            let is_dir = path.is_dir();
            let (size, modified, modified_dt) = if let Ok(meta) = entry.metadata() {
                let sz = meta.len();
                let dt: Option<DateTime<Utc>> = meta.modified().ok().map(|st| st.into());
                let mod_str = dt
                    .map(FileExplorerItem::format_datetime)
                    .unwrap_or_else(|| "Unknown".to_string());
                (sz, if is_dir { "- -".to_string() } else { mod_str }, dt)
            } else {
                (0, "- -".to_string(), None)
            };

            items.push(FileExplorerItem::new(
                name,
                path.to_string_lossy().to_string(),
                is_dir,
                size,
                modified,
                modified_dt,
            ));
        }

        // Sort: directories first, then alphabetical by lowercase name
        items.sort_by(|a, b| {
            if a.is_dir && !b.is_dir {
                std::cmp::Ordering::Less
            } else if !a.is_dir && b.is_dir {
                std::cmp::Ordering::Greater
            } else {
                a.name.to_lowercase().cmp(&b.name.to_lowercase())
            }
        });

        // Insert parent directory ".." if not root and no active filter
        if filter_lower.is_empty() {
            if let Some(parent) = target_dir.parent() {
                if parent != target_dir {
                    items.insert(
                        0,
                        FileExplorerItem::parent_dir(&parent.to_string_lossy()),
                    );
                }
            }
        }

        Ok(items)
    }

    pub fn create_local_file(dir_path: &Path, file_name: &str) -> std::io::Result<PathBuf> {
        let dest = dir_path.join(file_name);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        if !dest.exists() {
            File::create(&dest)?;
        }
        Ok(dest)
    }

    pub fn create_local_dir(dir_path: &Path, dir_name: &str) -> std::io::Result<PathBuf> {
        let dest = dir_path.join(dir_name);
        fs::create_dir_all(&dest)?;
        Ok(dest)
    }

    pub fn delete_local(target_path: &Path) -> std::io::Result<()> {
        if target_path.is_dir() {
            fs::remove_dir_all(target_path)?;
        } else if target_path.exists() {
            fs::remove_file(target_path)?;
        }
        Ok(())
    }

    pub fn rename_local(old_path: &Path, new_name: &str) -> std::io::Result<PathBuf> {
        let parent = old_path.parent().unwrap_or_else(|| Path::new("."));
        let new_path = parent.join(new_name);
        fs::rename(old_path, &new_path)?;
        Ok(new_path)
    }

    pub fn copy_local(
        src_path: &Path,
        dest_dir: &Path,
        mut on_progress: Option<&mut (dyn FnMut(u64, u64) + '_)>,
    ) -> std::io::Result<PathBuf> {
        fs::create_dir_all(dest_dir)?;
        let name = src_path
            .file_name()
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "Invalid source path"))?;
        let dest_path = dest_dir.join(name);

        if src_path.is_dir() {
            let sub_cb = on_progress.as_mut().map(|cb| &mut **cb as &mut dyn FnMut(u64, u64));
            Self::copy_dir_recursive(src_path, &dest_path, sub_cb)?;
        } else {
            let total = fs::metadata(src_path)?.len();
            let mut src_file = File::open(src_path)?;
            let mut dest_file = File::create(&dest_path)?;
            let mut buf = [0u8; 64 * 1024];
            let mut copied = 0u64;

            loop {
                let n = src_file.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                dest_file.write_all(&buf[..n])?;
                copied += n as u64;
                if let Some(ref mut cb) = on_progress {
                    cb(copied, total);
                }
            }
        }
        Ok(dest_path)
    }

    fn copy_dir_recursive(
        src: &Path,
        dest: &Path,
        mut on_progress: Option<&mut (dyn FnMut(u64, u64) + '_)>,
    ) -> std::io::Result<()> {
        fs::create_dir_all(dest)?;
        for entry in fs::read_dir(src)?.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let new_dest = dest.join(name);
            if path.is_dir() {
                let sub_cb = on_progress.as_mut().map(|cb| &mut **cb as &mut dyn FnMut(u64, u64));
                Self::copy_dir_recursive(&path, &new_dest, sub_cb)?;
            } else {
                let total = entry.metadata()?.len();
                let mut src_file = File::open(&path)?;
                let mut dest_file = File::create(&new_dest)?;
                let mut buf = [0u8; 64 * 1024];
                let mut copied = 0u64;
                loop {
                    let n = src_file.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    dest_file.write_all(&buf[..n])?;
                    copied += n as u64;
                    if let Some(ref mut cb) = on_progress {
                        cb(copied, total);
                    }
                }
            }
        }
        Ok(())
    }

    pub fn move_local(src_path: &Path, dest_dir: &Path) -> std::io::Result<PathBuf> {
        let name = src_path
            .file_name()
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "Invalid source path"))?;
        let dest_path = dest_dir.join(name);
        if fs::rename(src_path, &dest_path).is_err() {
            Self::copy_local(src_path, dest_dir, None)?;
            Self::delete_local(src_path)?;
        }
        Ok(dest_path)
    }

    pub fn read_local_text(file_path: &Path) -> std::io::Result<String> {
        fs::read_to_string(file_path)
    }

    pub fn write_local_text(file_path: &Path, content: &str) -> std::io::Result<()> {
        if let Some(parent) = file_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(file_path, content)
    }

    pub fn merge_local(
        src_paths: &[PathBuf],
        dest_dir: &Path,
        new_file_name: &str,
    ) -> std::io::Result<PathBuf> {
        fs::create_dir_all(dest_dir)?;
        let out_path = dest_dir.join(new_file_name);
        let mut out_file = File::create(&out_path)?;

        for (i, p) in src_paths.iter().enumerate() {
            if p.is_file() {
                let mut in_file = File::open(p)?;
                std::io::copy(&mut in_file, &mut out_file)?;
                if i + 1 < src_paths.len() {
                    out_file.write_all(b"\n")?;
                }
            }
        }
        Ok(out_path)
    }

    // ==========================================
    // Archive Operations (.zip & .tar.gz)
    // ==========================================

    pub fn create_zip(src_paths: &[PathBuf], dest_zip: &Path) -> std::io::Result<()> {
        if let Some(parent) = dest_zip.parent() {
            fs::create_dir_all(parent)?;
        }
        let file = File::create(dest_zip)?;
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .unix_permissions(0o755);

        for p in src_paths {
            if p.is_file() {
                let name = p.file_name().unwrap().to_string_lossy();
                zip.start_file(name.as_ref(), options)?;
                let mut f = File::open(p)?;
                std::io::copy(&mut f, &mut zip)?;
            } else if p.is_dir() {
                Self::add_dir_to_zip(&mut zip, p, p, options)?;
            }
        }
        zip.finish()?;
        Ok(())
    }

    fn add_dir_to_zip<W: Write + std::io::Seek>(
        zip: &mut ZipWriter<W>,
        base_dir: &Path,
        current_dir: &Path,
        options: SimpleFileOptions,
    ) -> std::io::Result<()> {
        for entry in fs::read_dir(current_dir)?.flatten() {
            let path = entry.path();
            let relative = path
                .strip_prefix(base_dir)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");

            if path.is_dir() {
                zip.add_directory(format!("{}/", relative), options)?;
                Self::add_dir_to_zip(zip, base_dir, &path, options)?;
            } else if path.is_file() {
                zip.start_file(&relative, options)?;
                let mut f = File::open(&path)?;
                std::io::copy(&mut f, zip)?;
            }
        }
        Ok(())
    }

    pub fn extract_zip(zip_path: &Path, dest_dir: &Path) -> std::io::Result<()> {
        fs::create_dir_all(dest_dir)?;
        let file = File::open(zip_path)?;
        let mut archive = ZipArchive::new(file)?;

        for i in 0..archive.len() {
            let mut file = archive.by_index(i)?;
            let outpath = match file.enclosed_name() {
                Some(path) => dest_dir.join(path),
                None => continue,
            };

            if file.is_dir() {
                fs::create_dir_all(&outpath)?;
            } else {
                if let Some(p) = outpath.parent() {
                    fs::create_dir_all(p)?;
                }
                let mut outfile = File::create(&outpath)?;
                std::io::copy(&mut file, &mut outfile)?;
            }
        }
        Ok(())
    }

    pub fn create_tar_gz(src_paths: &[PathBuf], dest_tar_gz: &Path) -> std::io::Result<()> {
        if let Some(parent) = dest_tar_gz.parent() {
            fs::create_dir_all(parent)?;
        }
        let tar_gz = File::create(dest_tar_gz)?;
        let enc = GzEncoder::new(tar_gz, Compression::default());
        let mut tar = TarBuilder::new(enc);

        for p in src_paths {
            let name = p.file_name().unwrap_or(p.as_os_str());
            if p.is_file() {
                let mut f = File::open(p)?;
                tar.append_file(name, &mut f)?;
            } else if p.is_dir() {
                tar.append_dir_all(name, p)?;
            }
        }
        tar.finish()?;
        Ok(())
    }

    pub fn extract_tar_gz(tar_gz_path: &Path, dest_dir: &Path) -> std::io::Result<()> {
        fs::create_dir_all(dest_dir)?;
        let tar_gz = File::open(tar_gz_path)?;
        let tar = GzDecoder::new(tar_gz);
        let mut archive = TarArchive::new(tar);
        archive.unpack(dest_dir)?;
        Ok(())
    }

    // ==========================================
    // Remote SSH Command Generators & LS Parser
    // ==========================================

    pub fn parse_ls_output(
        raw_output: &str,
        current_remote_dir: &str,
        filter: &str,
    ) -> Vec<FileExplorerItem> {
        let mut items = Vec::new();
        let filter_lower = filter.trim().to_ascii_lowercase();
        let clean_dir = current_remote_dir.trim_end_matches('/');
        let base_dir = if clean_dir.is_empty() { "/" } else { clean_dir };

        for line in raw_output.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() < 9 {
                continue;
            }
            let permissions = parts[0];
            let is_dir = permissions.starts_with('d');
            let size = parts[4].parse::<u64>().unwrap_or(0);
            let name = parts[8..].join(" ");

            if name == "." || name == ".." {
                continue;
            }

            if !filter_lower.is_empty() && !name.to_ascii_lowercase().contains(&filter_lower) {
                continue;
            }

            let date_str = format!("{} {} {}", parts[5], parts[6], parts[7]);
            let full_path = if base_dir == "/" {
                format!("/{}", name)
            } else {
                format!("{}/{}", base_dir, name)
            };

            items.push(FileExplorerItem::new(
                name,
                full_path,
                is_dir,
                size,
                if is_dir { "- -".to_string() } else { date_str },
                None,
            ));
        }

        // Sort: directories first, then alphabetical by name
        items.sort_by(|a, b| {
            if a.is_dir && !b.is_dir {
                std::cmp::Ordering::Less
            } else if !a.is_dir && b.is_dir {
                std::cmp::Ordering::Greater
            } else {
                a.name.to_lowercase().cmp(&b.name.to_lowercase())
            }
        });

        // Insert parent directory ".." if not root and no active filter
        if filter_lower.is_empty() && base_dir != "/" {
            let parent_dir = match base_dir.rfind('/') {
                Some(0) => "/",
                Some(idx) => &base_dir[..idx],
                None => "/",
            };
            items.insert(0, FileExplorerItem::parent_dir(parent_dir));
        }

        items
    }

    pub fn build_remote_cat_cmd(path: &str) -> String {
        format!("cat \"{}\"", path)
    }

    pub fn build_remote_touch_cmd(path: &str) -> String {
        format!("touch \"{}\"", path)
    }

    pub fn build_remote_mkdir_cmd(path: &str) -> String {
        format!("mkdir -p \"{}\"", path)
    }

    pub fn build_remote_rm_cmd(path: &str) -> String {
        format!("rm -rf \"{}\"", path)
    }

    pub fn build_remote_mv_cmd(src: &str, dest: &str) -> String {
        format!("mv \"{}\" \"{}\"", src, dest)
    }

    pub fn build_remote_write_base64_cmd(path: &str, content_base64: &str) -> String {
        format!("echo \"{}\" | base64 -d > \"{}\"", content_base64, path)
    }

    pub fn build_remote_merge_cmd(src_paths: &[String], dest_path: &str) -> String {
        let escaped: Vec<String> = src_paths.iter().map(|p| format!("\"{}\"", p)).collect();
        format!("cat {} > \"{}\"", escaped.join(" "), dest_path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn local_filesystem_lifecycle_and_copy_merge() {
        let temp_dir = std::env::temp_dir().join(format!("nexus_test_fx_{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&temp_dir).unwrap();

        // Create file & dir
        let f1 = FileExplorerService::create_local_file(&temp_dir, "alpha.txt").unwrap();
        FileExplorerService::write_local_text(&f1, "Alpha Line").unwrap();
        let sub = FileExplorerService::create_local_dir(&temp_dir, "sub").unwrap();
        let f2 = FileExplorerService::create_local_file(&sub, "beta.txt").unwrap();
        FileExplorerService::write_local_text(&f2, "Beta Line").unwrap();

        // List
        let items = FileExplorerService::list_local(&temp_dir, "").unwrap();
        assert!(items.iter().any(|i| i.name == "alpha.txt"));
        assert!(items.iter().any(|i| i.name == "sub" && i.is_dir));

        // Copy recursive
        let dest_copy = temp_dir.join("dest_copy");
        FileExplorerService::copy_local(&sub, &dest_copy, None).unwrap();
        assert!(dest_copy.join("sub").join("beta.txt").exists());

        // Merge files
        let merged = FileExplorerService::merge_local(&[f1.clone(), f2.clone()], &temp_dir, "merged.txt").unwrap();
        let content = FileExplorerService::read_local_text(&merged).unwrap();
        assert!(content.contains("Alpha Line\nBeta Line"));

        // Delete
        FileExplorerService::delete_local(&temp_dir).unwrap();
        assert!(!temp_dir.exists());
    }

    #[test]
    fn archive_zip_and_tar_gz_round_trip() {
        let temp_dir = std::env::temp_dir().join(format!("nexus_test_arch_{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&temp_dir).unwrap();

        let doc1 = temp_dir.join("file1.txt");
        let doc2 = temp_dir.join("file2.txt");
        fs::write(&doc1, "Hello Zip").unwrap();
        fs::write(&doc2, "Hello Tar").unwrap();

        // ZIP
        let zip_path = temp_dir.join("archive.zip");
        FileExplorerService::create_zip(&[doc1.clone(), doc2.clone()], &zip_path).unwrap();
        let zip_extract = temp_dir.join("zip_out");
        FileExplorerService::extract_zip(&zip_path, &zip_extract).unwrap();
        assert_eq!(fs::read_to_string(zip_extract.join("file1.txt")).unwrap(), "Hello Zip");

        // TAR.GZ
        let tar_path = temp_dir.join("archive.tar.gz");
        FileExplorerService::create_tar_gz(&[doc1.clone(), doc2.clone()], &tar_path).unwrap();
        let tar_extract = temp_dir.join("tar_out");
        FileExplorerService::extract_tar_gz(&tar_path, &tar_extract).unwrap();
        assert_eq!(fs::read_to_string(tar_extract.join("file2.txt")).unwrap(), "Hello Tar");

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn parse_ls_output_correctly_builds_file_items() {
        let raw = "\
total 24
drwxr-xr-x  3 root root 4096 Oct 30 14:00 .
drwxr-xr-x 20 root root 4096 Oct 29 10:00 ..
-rw-r--r--  1 root root 1024 Oct 30 14:15 server.conf
drwxr-xr-x  2 root root 4096 Oct 30 14:20 scripts
";
        let items = FileExplorerService::parse_ls_output(raw, "/etc/nexus", "");
        assert_eq!(items.len(), 3); // ".." parent + "scripts" dir + "server.conf" file
        assert!(items[0].is_parent_dir());
        assert_eq!(items[0].path, "/etc");
        assert_eq!(items[1].name, "scripts");
        assert!(items[1].is_dir);
        assert_eq!(items[2].name, "server.conf");
        assert_eq!(items[2].size, 1024);
    }
}
