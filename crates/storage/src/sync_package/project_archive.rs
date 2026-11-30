//! A portable snapshot of selected projects, with a shared content-addressed blob set.

use std::{
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};
use zip::{CompressionMethod, ZipArchive, ZipWriter, result::ZipError, write::SimpleFileOptions};

use super::*;

mod rows;
#[cfg(test)]
mod tests;

const FORMAT: &str = "renovel-project-archive";
const VERSION: u32 = 1;
const PROJECT_SCHEMA: i64 = 31;
const MANIFEST: &str = "manifest.json";
const MAX_PROJECTS: usize = 256;
const MAX_ENTRIES: usize = 65_536;
const MAX_MANIFEST_BYTES: u64 = 32 * 1024;
const MAX_SPLIT_BYTES: u64 = 128 * 1024 * 1024;
const MAX_PROJECT_METADATA_BYTES: u64 = 2048 * 1024 * 1024;
const MAX_EXPANDED_BYTES: u64 = 4 * 1024 * 1024 * 1024;
pub const MAX_PROJECT_ARCHIVE_BYTES: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum ProjectArchiveError {
    #[error("{0}")]
    Invalid(String),
    #[error("项目包超出大小或数量上限，请分批操作。单个 ZIP 上限为 2 GiB。")]
    TooLarge,
    #[error("单个项目解压后的记录超过 2048 MiB，无法完整导入或导出。")]
    ProjectMetadataTooLarge,
    #[error("所选项目已不存在（{0}），请刷新工作台后重试。")]
    MissingProject(EntityId),
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Zip(#[from] ZipError),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectReaderProgress {
    pub chapter_id: String,
    pub index: Option<u32>,
}

impl ProjectReaderProgress {
    fn valid(&self) -> bool {
        !self.chapter_id.trim().is_empty()
            && self.chapter_id.len() <= 256
            && !self.chapter_id.chars().any(char::is_control)
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectArchiveImport {
    pub project_id: EntityId,
    pub name: String,
    pub already_imported: bool,
    pub reader_progress: Option<ProjectReaderProgress>,
    pub models_need_setup: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Manifest {
    format: String,
    version: u32,
    archive_id: EntityId,
    project_ids: Vec<EntityId>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProjectEntry {
    project: ProjectPackage,
    reader_progress: Option<ProjectReaderProgress>,
}

struct BlobFiles {
    root: PathBuf,
    sizes: BTreeMap<String, u64>,
}

impl PackageBlobs for BlobFiles {
    fn byte_len(&self, hash: &str) -> Option<u64> {
        self.sizes.get(hash).copied()
    }

    fn read(&self, hash: &str) -> Result<Cow<'_, [u8]>, StorageError> {
        let size = self
            .byte_len(hash)
            .ok_or_else(|| StorageError::BlobMissing(hash.to_owned()))?;
        if size > MAX_SPLIT_BYTES {
            return Err(super::invalid_package(
                "split data exceeds the project archive limit",
            ));
        }
        Ok(Cow::Owned(fs::read(self.root.join(hash))?))
    }
}

struct EntryBudget {
    bytes: u64,
    entries: usize,
}

impl EntryBudget {
    fn add(&mut self, size: u64, entry_limit: u64) -> Result<(), ProjectArchiveError> {
        self.entries += 1;
        self.bytes = self.bytes.saturating_add(size);
        if size > entry_limit || self.entries > MAX_ENTRIES || self.bytes > MAX_EXPANDED_BYTES {
            return Err(ProjectArchiveError::TooLarge);
        }
        Ok(())
    }

    fn add_project_metadata(&mut self, size: u64) -> Result<(), ProjectArchiveError> {
        if size > MAX_PROJECT_METADATA_BYTES {
            return Err(ProjectArchiveError::ProjectMetadataTooLarge);
        }
        self.add(size, MAX_PROJECT_METADATA_BYTES)
    }
}

fn invalid(message: impl Into<String>) -> ProjectArchiveError {
    ProjectArchiveError::Invalid(message.into())
}

fn project_path(id: EntityId) -> String {
    format!("projects/{id}.json")
}

fn check_selection(ids: &[EntityId]) -> Result<(), ProjectArchiveError> {
    if ids.len() > MAX_PROJECTS {
        return Err(ProjectArchiveError::TooLarge);
    }
    let distinct = ids.iter().copied().collect::<BTreeSet<_>>();
    if distinct.is_empty() || distinct.len() != ids.len() || distinct.contains(&EntityId::nil()) {
        return Err(invalid("请选择有效且不重复的项目。"));
    }
    Ok(())
}

fn valid_hash(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn encode_file(path: &Path, value: &impl Serialize) -> Result<u64, ProjectArchiveError> {
    let mut file = BufWriter::new(File::create(path)?);
    serde_json::to_writer(&mut file, value)?;
    file.flush()?;
    Ok(file.get_ref().metadata()?.len())
}

fn copy_checksummed(
    input: impl Read,
    mut output: impl Write,
    expected_len: u64,
) -> Result<(u64, String), io::Error> {
    let mut input = input.take(expected_len + 1);
    let mut digest = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    let mut size = 0;
    loop {
        let count = input.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        size += count as u64;
        digest.update(&buffer[..count]);
        output.write_all(&buffer[..count])?;
    }
    Ok((size, format!("{:x}", digest.finalize())))
}

fn compressed_entry_options(level: i64) -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(level))
}

impl Storage {
    pub fn project_archive_file(&self) -> Result<tempfile::NamedTempFile, ProjectArchiveError> {
        Ok(tempfile::NamedTempFile::new_in(
            self.blobs.root.join(".staging"),
        )?)
    }

    pub fn write_project_archive(
        &self,
        project_ids: &[EntityId],
        reader_progress: &BTreeMap<EntityId, ProjectReaderProgress>,
        output: File,
    ) -> Result<File, ProjectArchiveError> {
        check_selection(project_ids)?;
        let staged = tempfile::tempdir_in(self.blobs.root.join(".staging"))?;
        let directory = staged.path();
        let manifest = Manifest {
            format: FORMAT.into(),
            version: VERSION,
            archive_id: EntityId::new_v4(),
            project_ids: project_ids.to_vec(),
        };
        fs::create_dir(directory.join("projects"))?;
        fs::create_dir(directory.join("blobs"))?;
        let mut budget = EntryBudget {
            bytes: 0,
            entries: 0,
        };
        budget.add(
            encode_file(&directory.join(MANIFEST), &manifest)?,
            MAX_MANIFEST_BYTES,
        )?;
        let mut blobs = BTreeMap::new();
        {
            let mut connection = self.lock()?;
            // Keep the selected projects in one snapshot. Pin immutable blobs
            // before releasing the reservation so concurrent deletion can proceed
            // while the ZIP is written.
            let transaction = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(StorageError::from)?;
            for &id in project_ids {
                let project = rows::capture(&transaction, id, &self.blobs.root)?;
                for hash in rows::blob_hashes(&project.tables)? {
                    if blobs.contains_key(&hash) {
                        continue;
                    }
                    let original = self.blobs.path_for(&hash);
                    let size = fs::metadata(&original)
                        .map_err(|error| {
                            if error.kind() == io::ErrorKind::NotFound {
                                invalid(format!(
                                    "项目「{}」缺少内容文件，无法生成完整项目包。",
                                    rows::name(&project).unwrap_or_default()
                                ))
                            } else {
                                error.into()
                            }
                        })?
                        .len();
                    budget.add(size, MAX_PROJECT_ARCHIVE_BYTES)?;
                    let pin = directory.join("blobs").join(&hash);
                    if fs::hard_link(&original, &pin).is_err() {
                        fs::copy(&original, &pin)?;
                    }
                    blobs.insert(hash, size);
                }
                let entry = ProjectEntry {
                    project,
                    reader_progress: reader_progress
                        .get(&id)
                        .filter(|position| position.valid())
                        .cloned(),
                };
                budget.add_project_metadata(encode_file(
                    &directory.join(project_path(id)),
                    &entry,
                )?)?;
            }
            transaction.commit().map_err(StorageError::from)?;
        }
        let mut zip = ZipWriter::new(BufWriter::new(output));
        for path in std::iter::once(MANIFEST.to_owned())
            .chain(project_ids.iter().copied().map(project_path))
        {
            let mut input = File::open(directory.join(&path))?;
            zip.start_file(path, compressed_entry_options(6))?;
            io::copy(&mut input, &mut zip)?;
        }
        for (hash, size) in blobs {
            let path = format!("blobs/{hash}");
            let input = File::open(directory.join(&path))?;
            let options = if size >= 16 * 1024 * 1024 {
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored)
            } else {
                compressed_entry_options(1)
            };
            zip.start_file(path, options)?;
            let (copied, actual) = copy_checksummed(input, &mut zip, size)?;
            if copied != size || actual != hash {
                return Err(invalid("项目内容文件已损坏，无法生成完整项目包。"));
            }
        }
        let mut file = zip
            .finish()?
            .into_inner()
            .map_err(|error| error.into_error())?;
        if file.metadata()?.len() > MAX_PROJECT_ARCHIVE_BYTES {
            return Err(ProjectArchiveError::TooLarge);
        }
        file.seek(SeekFrom::Start(0))?;
        Ok(file)
    }

    pub fn import_project_archive(
        &self,
        input: File,
    ) -> Result<Vec<ProjectArchiveImport>, ProjectArchiveError> {
        if input.metadata()?.len() > MAX_PROJECT_ARCHIVE_BYTES {
            return Err(ProjectArchiveError::TooLarge);
        }
        let mut zip = ZipArchive::new(BufReader::new(input))?;
        if zip.len() > MAX_ENTRIES {
            return Err(ProjectArchiveError::TooLarge);
        }
        let manifest: Manifest = {
            let entry = zip.by_name(MANIFEST)?;
            if entry.size() > MAX_MANIFEST_BYTES {
                return Err(ProjectArchiveError::TooLarge);
            }
            serde_json::from_reader(BufReader::new(entry.take(MAX_MANIFEST_BYTES + 1)))?
        };
        if manifest.format != FORMAT || manifest.version != VERSION || manifest.archive_id.is_nil()
        {
            return Err(invalid("此 ZIP 不是当前版本支持的 RENovel 项目包。"));
        }
        check_selection(&manifest.project_ids)?;
        let staged = tempfile::tempdir_in(self.blobs.root.join(".staging"))?;
        let (blobs, checksums) = stage_import(&mut zip, staged.path(), &manifest)?;
        let mut published = Vec::new();
        let result = self.publish_project_archive(
            staged.path(),
            &manifest,
            &blobs,
            &checksums,
            &mut published,
        );
        if result.is_err() {
            for hash in published {
                self.cleanup_unreferenced_blob(&hash);
            }
        }
        match result {
            Err(ProjectArchiveError::Storage(StorageError::Sqlite(error)))
                if error.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation) =>
            {
                Err(invalid("项目包的项目关联不完整或与本地数据冲突。"))
            }
            other => other,
        }
    }

    fn publish_project_archive(
        &self,
        staged: &Path,
        manifest: &Manifest,
        blobs: &BlobFiles,
        checksums: &BTreeMap<String, String>,
        published: &mut Vec<String>,
    ) -> Result<Vec<ProjectArchiveImport>, ProjectArchiveError> {
        let mut connection = self.lock()?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(StorageError::from)?;
        transaction
            .execute_batch("PRAGMA defer_foreign_keys = ON;")
            .map_err(StorageError::from)?;
        let schema = rows::ArchiveTables::new(&transaction)?;
        let mut used = BTreeSet::new();
        let mut registered = BTreeSet::new();
        let mut imported = Vec::with_capacity(manifest.project_ids.len());
        for &source_id in &manifest.project_ids {
            let entry_path = project_path(source_id);
            let mut entry: ProjectEntry =
                serde_json::from_reader(BufReader::new(File::open(staged.join(&entry_path))?))?;
            schema.validate(&entry.project, source_id, blobs)?;
            let referenced = rows::blob_hashes(&entry.project.tables)?;
            used.extend(referenced.iter().cloned());
            let target = rows::copy_id(
                manifest.archive_id,
                &format!("{source_id}:{}", checksums[&entry_path]),
            );
            let existing = rows::installed_name(&transaction, target)?;
            let models_need_setup = rows::needs_models(&transaction, &entry.project)?;
            if existing.is_none() {
                for hash in referenced {
                    if registered.insert(hash.clone()) {
                        self.publish_archive_blob(&transaction, blobs, &hash, published)?;
                    }
                }
                schema.restore(
                    &transaction,
                    &mut entry.project,
                    manifest.archive_id,
                    target,
                    blobs,
                )?;
            }
            let already_imported = existing.is_some();
            imported.push(ProjectArchiveImport {
                project_id: target,
                name: existing.unwrap_or(rows::name(&entry.project)?),
                already_imported,
                reader_progress: entry.reader_progress.filter(ProjectReaderProgress::valid),
                models_need_setup,
            });
        }
        if used.len() != blobs.sizes.len() {
            return Err(invalid("项目包含有未被项目引用的内容文件。"));
        }
        transaction.commit().map_err(StorageError::from)?;
        Ok(imported)
    }

    fn publish_archive_blob(
        &self,
        transaction: &rusqlite::Transaction<'_>,
        blobs: &BlobFiles,
        hash: &str,
        published: &mut Vec<String>,
    ) -> Result<(), ProjectArchiveError> {
        let size = blobs
            .sizes
            .get(hash)
            .ok_or_else(|| invalid("项目包缺少内容文件。"))?;
        let target = self.blobs.path_for(hash);
        if target.exists() {
            if fs::metadata(&target)?.len() != *size || super::super::digest_file(&target)? != hash
            {
                return Err(invalid("本地已有同名内容文件损坏，无法导入此项目包。"));
            }
        } else {
            let source = blobs.root.join(hash);
            if fs::hard_link(&source, &target).is_err() {
                let mut copy = self.project_archive_file()?;
                io::copy(&mut File::open(source)?, &mut copy)?;
                copy.as_file().sync_all()?;
                copy.persist(target).map_err(|error| error.error)?;
            }
            published.push(hash.to_owned());
        }
        transaction
            .execute(
                "INSERT OR IGNORE INTO blobs(hash,byte_len,created_at) VALUES (?1,?2,?3)",
                params![hash, *size as i64, super::super::now()],
            )
            .map_err(StorageError::from)?;
        Ok(())
    }
}

fn stage_import(
    zip: &mut ZipArchive<impl Read + Seek>,
    directory: &Path,
    manifest: &Manifest,
) -> Result<(BlobFiles, BTreeMap<String, String>), ProjectArchiveError> {
    let mut expected = manifest
        .project_ids
        .iter()
        .copied()
        .map(project_path)
        .collect::<BTreeSet<_>>();
    let mut checksums = BTreeMap::new();
    let mut seen_manifest = false;
    let mut blobs = BlobFiles {
        root: directory.join("blobs"),
        sizes: BTreeMap::new(),
    };
    fs::create_dir(directory.join("projects"))?;
    fs::create_dir(&blobs.root)?;
    let mut budget = EntryBudget {
        bytes: 0,
        entries: 0,
    };
    for index in 0..zip.len() {
        let entry = zip.by_index(index)?;
        let name = entry.name().to_owned();
        let size = entry.size();
        let hash = name.strip_prefix("blobs/").filter(|hash| valid_hash(hash));
        if name == MANIFEST {
            budget.add(size, MAX_MANIFEST_BYTES)?;
        } else if hash.is_some() {
            budget.add(size, MAX_PROJECT_ARCHIVE_BYTES)?;
        } else {
            budget.add_project_metadata(size)?;
        }
        if name == MANIFEST && !seen_manifest {
            seen_manifest = true;
            continue;
        }
        if entry.is_dir()
            || (!expected.remove(&name) && hash.is_none())
            || hash.is_some_and(|hash| blobs.sizes.contains_key(hash))
        {
            return Err(invalid("项目包含有无法识别或重复的文件。"));
        }
        let mut output = BufWriter::new(File::create(directory.join(&name))?);
        let (written, checksum) = copy_checksummed(entry, &mut output, size)?;
        output.flush()?;
        if written != size || hash.is_some_and(|hash| hash != checksum) {
            return Err(invalid("项目包内容校验失败，请重新导出或传输。"));
        }
        if let Some(hash) = hash {
            output.get_ref().sync_all()?;
            blobs.sizes.insert(hash.to_owned(), size);
        } else {
            checksums.insert(name, checksum);
        }
    }
    if !expected.is_empty() {
        return Err(invalid("项目包不完整，缺少项目数据。"));
    }
    Ok((blobs, checksums))
}
