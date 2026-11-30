//! Durable scene-video drafts, inputs and results owned by the project.
use super::*;
use serde::{Deserialize, Serialize};

pub(super) const MIGRATION_30: &str = "
CREATE TABLE IF NOT EXISTS video_frames (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    scene_id TEXT NOT NULL,
    blob_hash TEXT NOT NULL REFERENCES blobs(hash),
    mime_type TEXT NOT NULL,
    width INTEGER NOT NULL,
    height INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS video_prompt_drafts (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    scene_id TEXT NOT NULL,
    input_json TEXT NOT NULL,
    snapshot_json TEXT NOT NULL,
    effective_prompt TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS video_prompt_scene ON video_prompt_drafts(project_id, scene_id, created_at);
CREATE TABLE IF NOT EXISTS video_jobs (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    scene_id TEXT NOT NULL,
    request_id TEXT NOT NULL,
    input_json TEXT NOT NULL,
    model_id TEXT NOT NULL,
    model_revision INTEGER NOT NULL,
    frame_blob_hash TEXT REFERENCES blobs(hash),
    frame_mime_type TEXT,
    status TEXT NOT NULL,
    provider_project_id TEXT,
    provider_frame_id TEXT,
    provider_request_id TEXT,
    blob_hash TEXT REFERENCES blobs(hash),
    error TEXT,
    revision INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE(project_id, request_id)
);
CREATE INDEX IF NOT EXISTS video_jobs_project ON video_jobs(project_id, created_at);
";

pub(super) fn migrate_composer(connection: &Connection) -> Result<(), StorageError> {
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS video_composer_drafts (
            id TEXT PRIMARY KEY,
            project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
            input_json TEXT NOT NULL,
            snapshot_json TEXT NOT NULL,
            first_frame_prompt TEXT NOT NULL,
            video_prompt TEXT NOT NULL,
            created_at INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS video_composer_project ON video_composer_drafts(project_id, created_at);",
    )?;
    let old_schema: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('video_jobs') WHERE name='scene_id' AND [notnull]=1)",
        [],
        |row| row.get(0),
    )?;
    if old_schema {
        connection.execute_batch(
            "CREATE TABLE video_jobs_composer (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                scene_id TEXT, request_id TEXT NOT NULL, input_json TEXT NOT NULL,
                model_id TEXT, model_revision INTEGER NOT NULL,
                frame_blob_hash TEXT REFERENCES blobs(hash), frame_mime_type TEXT,
                status TEXT NOT NULL, provider_project_id TEXT, provider_frame_id TEXT,
                provider_request_id TEXT, blob_hash TEXT REFERENCES blobs(hash), error TEXT,
                revision INTEGER NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
                UNIQUE(project_id, request_id)
             );
             INSERT INTO video_jobs_composer SELECT * FROM video_jobs;
             DROP TABLE video_jobs;
             ALTER TABLE video_jobs_composer RENAME TO video_jobs;
             CREATE INDEX video_jobs_project ON video_jobs(project_id, created_at);",
        )?;
    }
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS video_job_dismissals (
            job_id TEXT PRIMARY KEY REFERENCES video_jobs(id) ON DELETE CASCADE,
            revision INTEGER NOT NULL CHECK (revision >= 1)
        );",
    )?;
    Ok(())
}

pub(super) const MIGRATION_32: &str = "
CREATE TABLE IF NOT EXISTS video_frame_observations (
    id TEXT NOT NULL UNIQUE,
    asset_id TEXT NOT NULL REFERENCES image_assets(id) ON DELETE CASCADE,
    model_id TEXT NOT NULL,
    model_revision INTEGER NOT NULL,
    description TEXT NOT NULL,
    PRIMARY KEY(asset_id, model_id)
);";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoComposerDraft {
    pub id: EntityId,
    pub project_id: EntityId,
    pub input: serde_json::Value,
    pub snapshot: serde_json::Value,
    pub first_frame_prompt: String,
    pub video_prompt: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoFrameObservation {
    pub id: EntityId,
    pub asset_id: EntityId,
    pub model_id: EntityId,
    pub model_revision: i64,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoFrame {
    pub id: EntityId,
    pub project_id: EntityId,
    pub scene_id: String,
    pub blob_hash: String,
    pub mime_type: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoPromptDraft {
    pub id: EntityId,
    pub project_id: EntityId,
    pub scene_id: String,
    pub input: serde_json::Value,
    pub snapshot: serde_json::Value,
    pub effective_prompt: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoJob {
    pub id: EntityId,
    pub project_id: EntityId,
    pub scene_id: Option<String>,
    pub request_id: EntityId,
    pub input: serde_json::Value,
    pub model_id: Option<EntityId>,
    pub model_revision: i64,
    pub frame_blob_hash: Option<String>,
    #[serde(skip)]
    pub frame_mime_type: Option<String>,
    pub status: String,
    #[serde(skip)]
    pub provider_project_id: Option<String>,
    #[serde(skip)]
    pub provider_frame_id: Option<String>,
    pub provider_request_id: Option<String>,
    pub blob_hash: Option<String>,
    pub error: Option<String>,
    pub revision: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

const JOB_COLUMNS: &str = "id,project_id,scene_id,request_id,input_json,model_id,model_revision,frame_blob_hash,frame_mime_type,status,provider_project_id,provider_frame_id,provider_request_id,blob_hash,error,revision,created_at,updated_at";
const ACTIVE_STATUSES: &str =
    "('queued','generating_frame','uploading','waiting_slot','submitting','polling','downloading')";
const VISIBLE_JOB: &str = "NOT EXISTS(SELECT 1 FROM video_job_dismissals d WHERE d.job_id=job.id AND d.revision=job.revision)";
const RECOVERABLE_FAILURE: &str = "job.status IN ('frame_unknown','unknown','download_failed')";

fn clearable_video_notice() -> String {
    format!(
        "(job.status IN ('succeeded','failed','cancelled') OR {RECOVERABLE_FAILURE} OR (job.status='paused' AND job.provider_request_id IS NULL))"
    )
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoJobOverview {
    pub id: EntityId,
    pub project_id: EntityId,
    pub project_name: String,
    pub status: String,
    pub error: Option<String>,
    pub updated_at: i64,
    pub chapter_title: Option<String>,
    pub category_name: Option<String>,
    pub origin: Option<String>,
    pub operation: Option<String>,
    pub mode: Option<String>,
    pub duration_seconds: Option<u64>,
    pub revision: i64,
    pub clearable: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoJobOverviewPage {
    pub jobs: Vec<VideoJobOverview>,
    pub page: i64,
    pub total_pages: i64,
    pub clearable_count: i64,
    pub failed_count: i64,
}

#[derive(Deserialize)]
#[serde(tag = "scope", rename_all = "snake_case", deny_unknown_fields)]
pub enum VideoNoticeCleanup {
    Selected { jobs: Vec<VideoNoticeSelection> },
    Failed,
    All,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VideoNoticeSelection {
    pub id: EntityId,
    pub revision: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoNoticeCleanupResult {
    pub cleared: usize,
    pub skipped: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoJobNotifications {
    pub active_count: i64,
    pub results: Vec<VideoJobNotice>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoJobNotice {
    pub id: EntityId,
    pub revision: i64,
}

impl Storage {
    pub fn save_video_frame(
        &self,
        frame: &VideoFrame,
        bytes: &[u8],
    ) -> Result<VideoFrame, StorageError> {
        let mut connection = self.lock()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let blob = self.blobs.publish(bytes)?;
        register_blob(&transaction, &blob)?;
        transaction.execute(
            "INSERT INTO video_frames(id,project_id,scene_id,blob_hash,mime_type,width,height,created_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![frame.id.to_string(),frame.project_id.to_string(),frame.scene_id,blob.hash,frame.mime_type,frame.width,frame.height,now()],
        )?;
        transaction.commit()?;
        Ok(VideoFrame {
            blob_hash: blob.hash,
            ..frame.clone()
        })
    }

    pub fn video_frame(&self, project: EntityId, id: EntityId) -> Result<VideoFrame, StorageError> {
        self.lock()?.query_row(
            "SELECT scene_id,blob_hash,mime_type,width,height FROM video_frames WHERE id=?1 AND project_id=?2",
            params![id.to_string(),project.to_string()],
            |row| Ok(VideoFrame {
                id,project_id:project,scene_id:row.get(0)?,blob_hash:row.get(1)?,
                mime_type:row.get(2)?,width:row.get(3)?,height:row.get(4)?,
            }),
        ).optional()?.ok_or(StorageError::NotFound { entity: "video frame", id: id.to_string() })
    }

    pub fn save_video_prompt(&self, draft: &VideoPromptDraft) -> Result<(), StorageError> {
        self.lock()?.execute(
            "INSERT INTO video_prompt_drafts(id,project_id,scene_id,input_json,snapshot_json,effective_prompt,created_at) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![draft.id.to_string(),draft.project_id.to_string(),draft.scene_id,draft.input.to_string(),draft.snapshot.to_string(),draft.effective_prompt,draft.created_at],
        )?;
        Ok(())
    }

    pub fn video_prompt(
        &self,
        project: EntityId,
        id: EntityId,
    ) -> Result<VideoPromptDraft, StorageError> {
        self.lock()?.query_row(
            "SELECT scene_id,input_json,snapshot_json,effective_prompt,created_at FROM video_prompt_drafts WHERE id=?1 AND project_id=?2",
            params![id.to_string(),project.to_string()], |row| Ok(VideoPromptDraft {
                id,project_id:project,scene_id:row.get(0)?,input:read_json(row,1)?,
                snapshot:read_json(row,2)?,effective_prompt:row.get(3)?,created_at:row.get(4)?,
            }),
        ).optional()?.ok_or_else(|| StorageError::NotFound {entity:"video prompt",id:id.to_string()})
    }

    pub fn list_video_prompts(
        &self,
        project: EntityId,
        scene: &str,
    ) -> Result<Vec<VideoPromptDraft>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id,input_json,snapshot_json,effective_prompt,created_at FROM video_prompt_drafts WHERE project_id=?1 AND scene_id=?2 ORDER BY created_at DESC,rowid DESC LIMIT 100",
        )?;
        let drafts = statement
            .query_map(params![project.to_string(), scene], |row| {
                Ok(VideoPromptDraft {
                    id: parse_id_value(row.get::<_, String>(0)?)?,
                    project_id: project,
                    scene_id: scene.to_owned(),
                    input: read_json(row, 1)?,
                    snapshot: read_json(row, 2)?,
                    effective_prompt: row.get(3)?,
                    created_at: row.get(4)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(drafts)
    }

    pub fn save_video_frame_observation(
        &self,
        observation: &VideoFrameObservation,
    ) -> Result<(), StorageError> {
        self.lock()?.execute(
            "INSERT INTO video_frame_observations VALUES (?1,?2,?3,?4,?5)
             ON CONFLICT(asset_id,model_id) DO UPDATE SET
               id=excluded.id,model_revision=excluded.model_revision,description=excluded.description
             WHERE excluded.model_revision >= video_frame_observations.model_revision",
            params![
                observation.id.to_string(),
                observation.asset_id.to_string(),
                observation.model_id.to_string(),
                observation.model_revision,
                observation.description
            ],
        )?;
        Ok(())
    }

    pub fn video_frame_observation(
        &self,
        asset: EntityId,
        observation: EntityId,
        model: &ModelRecord,
    ) -> Result<Option<String>, StorageError> {
        self.read_lock()?
            .query_row(
                "SELECT description FROM video_frame_observations
                 WHERE asset_id=?1 AND id=?2 AND model_id=?3 AND model_revision=?4",
                params![
                    asset.to_string(),
                    observation.to_string(),
                    model.model.id.to_string(),
                    model.model.revision
                ],
                |row| row.get(0),
            )
            .optional()
            .map_err(StorageError::from)
    }

    pub fn save_video_composer_draft(
        &self,
        draft: &VideoComposerDraft,
    ) -> Result<(), StorageError> {
        self.lock()?.execute(
            "INSERT INTO video_composer_drafts VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![
                draft.id.to_string(),
                draft.project_id.to_string(),
                draft.input.to_string(),
                draft.snapshot.to_string(),
                draft.first_frame_prompt,
                draft.video_prompt,
                draft.created_at
            ],
        )?;
        Ok(())
    }

    pub fn video_composer_draft(
        &self,
        project: EntityId,
        id: EntityId,
    ) -> Result<VideoComposerDraft, StorageError> {
        self.read_lock()?.query_row(
            "SELECT id,project_id,input_json,snapshot_json,first_frame_prompt,video_prompt,created_at FROM video_composer_drafts WHERE project_id=?1 AND id=?2",
            params![project.to_string(),id.to_string()],
            video_composer_draft_from_row,
        ).optional()?.ok_or_else(|| StorageError::NotFound { entity: "video composer draft", id: id.to_string() })
    }

    pub fn list_video_composer_drafts(
        &self,
        project: EntityId,
        scene: Option<&str>,
    ) -> Result<Vec<VideoComposerDraft>, StorageError> {
        let connection = self.read_lock()?;
        let mut statement = connection.prepare(
            "SELECT id,project_id,input_json,snapshot_json,first_frame_prompt,video_prompt,created_at
             FROM video_composer_drafts WHERE project_id=?1
               AND json_extract(input_json,'$.source.kind') = CASE WHEN ?2 IS NULL THEN 'custom' ELSE 'scene' END
               AND json_extract(input_json,'$.source.sceneId') IS ?2
             ORDER BY created_at DESC,rowid DESC LIMIT 20",
        )?;
        Ok(statement
            .query_map(
                params![project.to_string(), scene],
                video_composer_draft_from_row,
            )?
            .collect::<Result<Vec<_>, _>>()?)
    }

    pub fn video_job_for_request(
        &self,
        project: EntityId,
        request: EntityId,
    ) -> Result<Option<VideoJob>, StorageError> {
        Ok(self
            .lock()?
            .query_row(
                &format!(
                    "SELECT {JOB_COLUMNS} FROM video_jobs WHERE project_id=?1 AND request_id=?2"
                ),
                params![project.to_string(), request.to_string()],
                video_job_from_row,
            )
            .optional()?)
    }

    pub fn create_video_job(&self, job: &VideoJob) -> Result<VideoJob, StorageError> {
        let mut connection = self.lock()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !job.input["composer"].is_null()
            && let Some(existing) = transaction.query_row(
                &format!("SELECT {JOB_COLUMNS} FROM video_jobs WHERE project_id=?1
                   AND status IN {ACTIVE_STATUSES}
                   AND json_remove(json_extract(input_json,'$.request'),'$.requestId')=json_remove(json_extract(?2,'$.request'),'$.requestId')
                   ORDER BY created_at DESC LIMIT 1"),
                params![job.project_id.to_string(), job.input.to_string()],
                video_job_from_row,
            ).optional()?
        {
            transaction.commit()?;
            return Ok(existing);
        }
        transaction.execute(
            "INSERT INTO video_jobs(id,project_id,scene_id,request_id,input_json,model_id,model_revision,frame_blob_hash,frame_mime_type,status,revision,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,1,?11,?11) ON CONFLICT(project_id,request_id) DO NOTHING",
            params![job.id.to_string(),job.project_id.to_string(),job.scene_id,job.request_id.to_string(),job.input.to_string(),job.model_id.map(|id| id.to_string()),job.model_revision,job.frame_blob_hash,job.frame_mime_type,job.status,now()],
        )?;
        let saved = transaction.query_row(
            &format!("SELECT {JOB_COLUMNS} FROM video_jobs WHERE project_id=?1 AND request_id=?2"),
            params![job.project_id.to_string(), job.request_id.to_string()],
            video_job_from_row,
        )?;
        transaction.commit()?;
        Ok(saved)
    }

    pub fn video_job(&self, id: EntityId) -> Result<VideoJob, StorageError> {
        self.lock()?
            .query_row(
                &format!("SELECT {JOB_COLUMNS} FROM video_jobs WHERE id=?1"),
                [id.to_string()],
                video_job_from_row,
            )
            .optional()?
            .ok_or(StorageError::NotFound {
                entity: "video task",
                id: id.to_string(),
            })
    }

    pub fn list_video_jobs(&self, project: EntityId) -> Result<Vec<VideoJob>, StorageError> {
        self.query_video_jobs(project, "1")
    }

    pub fn list_visible_video_jobs(
        &self,
        project: EntityId,
    ) -> Result<Vec<VideoJob>, StorageError> {
        // These tasks have stopped locally but still offer recovery in the
        // project, even after the user dismisses their background notice.
        self.query_video_jobs(
            project,
            &format!("({VISIBLE_JOB} OR {RECOVERABLE_FAILURE})"),
        )
    }

    fn query_video_jobs(
        &self,
        project: EntityId,
        filter: &str,
    ) -> Result<Vec<VideoJob>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            &format!("SELECT {JOB_COLUMNS} FROM video_jobs job WHERE project_id=?1 AND {filter} ORDER BY created_at DESC,rowid DESC"),
        )?;
        Ok(statement
            .query_map([project.to_string()], video_job_from_row)?
            .collect::<Result<Vec<_>, _>>()?)
    }

    pub fn video_job_overview(
        &self,
        requested_page: i64,
    ) -> Result<VideoJobOverviewPage, StorageError> {
        const PAGE_SIZE: i64 = 10;
        let connection = self.lock()?;
        let clearable = clearable_video_notice();
        let (total, clearable_count, failed_count): (i64, i64, i64) = connection.query_row(
            &format!(
                "SELECT COUNT(*), COUNT(*) FILTER(WHERE {clearable}),
              COUNT(*) FILTER(WHERE {clearable} AND job.status<>'succeeded')
              FROM video_jobs job WHERE {VISIBLE_JOB}"
            ),
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        let total_pages = 1 + (total - 1).max(0) / PAGE_SIZE;
        let page = requested_page.clamp(1, total_pages);
        let mut statement = connection.prepare(&format!(
            "SELECT job.id,job.project_id,projects.name,job.status,job.error,job.updated_at,job.input_json,job.revision,{clearable}
             FROM video_jobs job JOIN projects ON projects.id=job.project_id WHERE {VISIBLE_JOB}
             ORDER BY (job.status IN {ACTIVE_STATUSES}) DESC,job.created_at DESC,job.rowid DESC
             LIMIT ?1 OFFSET ?2"
        ))?;
        let jobs = statement
            .query_map(params![PAGE_SIZE, (page - 1) * PAGE_SIZE], |row| {
                let input = read_json(row, 6)?;
                let spec = &input["request"]["input"];
                Ok(VideoJobOverview {
                    id: parse_id_value(row.get(0)?)?,
                    project_id: parse_id_value(row.get(1)?)?,
                    project_name: row.get(2)?,
                    status: row.get(3)?,
                    error: row.get(4)?,
                    updated_at: row.get(5)?,
                    chapter_title: input["chapterTitle"].as_str().map(str::to_owned),
                    category_name: input["categoryName"].as_str().map(str::to_owned),
                    origin: input["origin"].as_str().map(str::to_owned),
                    operation: input["operation"].as_str().map(str::to_owned),
                    mode: spec["mode"].as_str().map(str::to_owned),
                    duration_seconds: spec["durationSeconds"].as_u64(),
                    revision: row.get(7)?,
                    clearable: row.get(8)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(VideoJobOverviewPage {
            jobs,
            page,
            total_pages,
            clearable_count,
            failed_count,
        })
    }

    pub fn video_job_notifications(&self) -> Result<VideoJobNotifications, StorageError> {
        let connection = self.read_lock()?;
        let active_count: i64 = connection.query_row(
            &format!("SELECT COUNT(*) FROM video_jobs WHERE status IN {ACTIVE_STATUSES}"),
            [],
            |row| row.get(0),
        )?;
        let mut statement = connection.prepare(&format!(
            "SELECT id,revision FROM video_jobs job WHERE {VISIBLE_JOB} AND status IN
             ('succeeded','failed','cancelled','unknown','frame_unknown','paused','download_failed')
             ORDER BY updated_at DESC,rowid DESC LIMIT 200",
        ))?;
        let results = statement
            .query_map([], |row| {
                Ok(VideoJobNotice {
                    id: parse_id_value(row.get::<_, String>(0)?)?,
                    revision: row.get(1)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(VideoJobNotifications {
            active_count,
            results,
        })
    }

    pub fn clear_video_notifications(
        &self,
        request: VideoNoticeCleanup,
    ) -> Result<VideoNoticeCleanupResult, StorageError> {
        let mut connection = self.lock()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let clearable = clearable_video_notice();
        let selection = format!(
            "INSERT OR REPLACE INTO video_job_dismissals(job_id,revision)
             SELECT job.id,job.revision FROM video_jobs job WHERE {VISIBLE_JOB} AND {clearable}"
        );
        let (cleared, skipped) = match request {
            VideoNoticeCleanup::Selected { jobs } => {
                if jobs.is_empty() || jobs.len() > 2_000 {
                    return Err(StorageError::InvalidPipelineConfig(
                        "请选择 1 至 2000 条视频通知".into(),
                    ));
                }
                let mut statement =
                    tx.prepare(&format!("{selection} AND job.id=?1 AND job.revision=?2"))?;
                let mut cleared = 0;
                for job in &jobs {
                    cleared += statement.execute(params![job.id.to_string(), job.revision])?;
                }
                (cleared, jobs.len() - cleared)
            }
            VideoNoticeCleanup::Failed => (
                tx.execute(&format!("{selection} AND job.status<>'succeeded'"), [])?,
                0,
            ),
            VideoNoticeCleanup::All => (tx.execute(&selection, [])?, 0),
        };
        tx.commit()?;
        Ok(VideoNoticeCleanupResult { cleared, skipped })
    }

    pub fn resumable_video_jobs(&self) -> Result<Vec<VideoJob>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            &format!("SELECT {JOB_COLUMNS} FROM video_jobs WHERE status IN {ACTIVE_STATUSES} ORDER BY created_at"),
        )?;
        Ok(statement
            .query_map([], video_job_from_row)?
            .collect::<Result<Vec<_>, _>>()?)
    }

    pub fn checkpoint_video_job(&self, job: &mut VideoJob) -> Result<(), StorageError> {
        let updated = now();
        let changed = self.lock()?.execute(
            "UPDATE video_jobs SET status=?1,provider_project_id=?2,provider_frame_id=?3,provider_request_id=?4,error=?5,revision=revision+1,updated_at=?6,frame_blob_hash=?7,frame_mime_type=?8 WHERE id=?9 AND revision=?10",
            params![job.status,job.provider_project_id,job.provider_frame_id,job.provider_request_id,job.error,updated,job.frame_blob_hash,job.frame_mime_type,job.id.to_string(),job.revision],
        )?;
        if changed != 1 {
            return Err(StorageError::InvalidPipelineConfig(
                "视频任务状态已更新，请刷新".into(),
            ));
        }
        job.revision += 1;
        job.updated_at = updated;
        Ok(())
    }

    pub fn video_staging_path(&self, id: EntityId) -> PathBuf {
        self.blobs
            .root
            .join(".staging")
            .join(format!("video-{id}.part"))
    }

    pub fn publish_video_job(&self, job: &mut VideoJob, staged: &Path) -> Result<(), StorageError> {
        let blob = BlobRef {
            hash: digest_file(staged)?,
            byte_len: fs::metadata(staged)?.len() as i64,
        };
        let mut connection = self.lock()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let status: Option<String> = transaction
            .query_row(
                "SELECT status FROM video_jobs WHERE id=?1 AND revision=?2",
                params![job.id.to_string(), job.revision],
                |row| row.get(0),
            )
            .optional()?;
        if status.as_deref() != Some("downloading") {
            return Err(StorageError::InvalidPipelineConfig(
                "视频任务已变更，成片尚未发布".into(),
            ));
        }
        let destination = self.blobs.path_for(&blob.hash);
        if destination.exists() {
            if digest_file(&destination)? != blob.hash {
                return Err(StorageError::InvalidPipelineConfig(
                    "视频文件摘要冲突".into(),
                ));
            }
        } else {
            fs::rename(staged, &destination)?;
        }
        register_blob(&transaction, &blob)?;
        let updated = now();
        transaction.execute(
            "UPDATE video_jobs SET status='succeeded',blob_hash=?1,error=NULL,revision=revision+1,updated_at=?2 WHERE id=?3",
            params![blob.hash,updated,job.id.to_string()],
        )?;
        transaction.commit()?;
        job.status = "succeeded".into();
        job.blob_hash = Some(blob.hash);
        job.error = None;
        job.revision += 1;
        job.updated_at = updated;
        Ok(())
    }

    pub fn video_media_path(&self, hash: &str) -> Result<PathBuf, StorageError> {
        if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(StorageError::InvalidPipelineConfig(
                "视频素材摘要无效".into(),
            ));
        }
        Ok(self.blobs.path_for(hash))
    }
}

fn register_blob(
    transaction: &rusqlite::Transaction<'_>,
    blob: &BlobRef,
) -> Result<(), StorageError> {
    transaction.execute(
        "INSERT OR IGNORE INTO blobs(hash,byte_len,created_at) VALUES (?1,?2,?3)",
        params![blob.hash, blob.byte_len, now()],
    )?;
    Ok(())
}

fn read_json(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<serde_json::Value> {
    let source: String = row.get(column)?;
    serde_json::from_str(&source).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            Box::new(error),
        )
    })
}

fn video_composer_draft_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<VideoComposerDraft> {
    Ok(VideoComposerDraft {
        id: parse_id_value(row.get(0)?)?,
        project_id: parse_id_value(row.get(1)?)?,
        input: read_json(row, 2)?,
        snapshot: read_json(row, 3)?,
        first_frame_prompt: row.get(4)?,
        video_prompt: row.get(5)?,
        created_at: row.get(6)?,
    })
}

fn video_job_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<VideoJob> {
    Ok(VideoJob {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        project_id: parse_id_value(row.get::<_, String>(1)?)?,
        scene_id: row.get(2)?,
        request_id: parse_id_value(row.get::<_, String>(3)?)?,
        input: read_json(row, 4)?,
        model_id: row
            .get::<_, Option<String>>(5)?
            .map(parse_id_value)
            .transpose()?,
        model_revision: row.get(6)?,
        frame_blob_hash: row.get(7)?,
        frame_mime_type: row.get(8)?,
        status: row.get(9)?,
        provider_project_id: row.get(10)?,
        provider_frame_id: row.get(11)?,
        provider_request_id: row.get(12)?,
        blob_hash: row.get(13)?,
        error: row.get(14)?,
        revision: row.get(15)?,
        created_at: row.get(16)?,
        updated_at: row.get(17)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clearing_video_notices_preserves_assets_live_jobs_and_newer_revisions() {
        let fixture = tempfile::tempdir().unwrap();
        let db = fixture.path().join("video.db");
        let blobs = fixture.path().join("blobs");
        let storage = Storage::open(&db, &blobs).unwrap();
        let project = storage.create_project("Video history").unwrap();
        let media = storage.put_blob(b"completed movie").unwrap();
        let mut ids = Vec::new();
        for (status, provider, content) in [
            ("succeeded", None, Some(media.hash.as_str())),
            ("succeeded", None, None),
            ("failed", None, None),
            ("paused", None, None),
            ("paused", Some("req_existing"), None),
            ("polling", Some("req_active"), None),
            ("frame_unknown", None, None),
            ("unknown", None, None),
            ("download_failed", Some("req_generated"), None),
        ] {
            let id = EntityId::new_v4();
            storage.lock().unwrap().execute(
                "INSERT INTO video_jobs(id,project_id,request_id,input_json,model_revision,status,revision,
                created_at,updated_at,provider_request_id,blob_hash) VALUES(?1,?2,?3,'{}',0,?4,1,1,1,?5,?6)",
                params![id.to_string(), project.id.to_string(), EntityId::new_v4().to_string(), status, provider, content],
            ).unwrap();
            ids.push(id);
        }
        let overview = storage.video_job_overview(1).unwrap();
        assert_eq!((overview.clearable_count, overview.failed_count), (7, 5));
        assert!(
            overview
                .jobs
                .iter()
                .find(|job| job.id == ids[6])
                .unwrap()
                .clearable
        );
        let selected = storage
            .clear_video_notifications(VideoNoticeCleanup::Selected {
                jobs: vec![
                    VideoNoticeSelection {
                        id: ids[0],
                        revision: 1,
                    },
                    VideoNoticeSelection {
                        id: ids[1],
                        revision: 2,
                    },
                    VideoNoticeSelection {
                        id: ids[5],
                        revision: 1,
                    },
                    VideoNoticeSelection {
                        id: ids[6],
                        revision: 1,
                    },
                ],
            })
            .unwrap();
        assert_eq!((selected.cleared, selected.skipped), (2, 2));
        let cleared = storage
            .clear_video_notifications(VideoNoticeCleanup::Failed)
            .unwrap();
        assert_eq!((cleared.cleared, cleared.skipped), (4, 0));
        assert_eq!(
            storage
                .clear_video_notifications(VideoNoticeCleanup::All)
                .unwrap()
                .cleared,
            1
        );
        drop(storage);
        let storage = Storage::open(db, blobs).unwrap();
        let visible = storage.list_visible_video_jobs(project.id).unwrap();
        assert_eq!(visible.len(), 5);
        assert!(visible.iter().all(|job| ids[4..].contains(&job.id)));
        assert_eq!(storage.video_job_overview(1).unwrap().jobs.len(), 2);
        let notices = storage.video_job_notifications().unwrap();
        assert_eq!(notices.active_count, 1);
        assert_eq!(notices.results.len(), 1);
        assert_eq!(notices.results[0].id, ids[4]);
        assert_eq!(storage.list_video_jobs(project.id).unwrap().len(), 9);
        assert_eq!(
            storage
                .read_blob(
                    storage
                        .video_job(ids[0])
                        .unwrap()
                        .blob_hash
                        .as_deref()
                        .unwrap()
                )
                .unwrap(),
            b"completed movie"
        );
        let mut recovered = storage.video_job(ids[6]).unwrap();
        recovered.status = "queued".into();
        storage.checkpoint_video_job(&mut recovered).unwrap();
        assert!(
            storage
                .video_job_overview(1)
                .unwrap()
                .jobs
                .iter()
                .any(|job| job.id == recovered.id && !job.clearable)
        );
    }

    #[test]
    fn overview_reads_across_projects_with_active_tasks_first_and_bounded_pages() {
        let fixture = tempfile::tempdir().unwrap();
        let storage =
            Storage::open(fixture.path().join("data.db"), fixture.path().join("blobs")).unwrap();
        let projects = [
            storage.create_project("First project").unwrap(),
            storage.create_project("Second project").unwrap(),
        ];
        let model = EntityId::new_v4();
        let input = serde_json::json!({
            "chapterTitle": "Chapter one", "categoryName": "Opening",
            "request": { "prompt": "Unlisted prompt", "input": { "mode": "i2v", "durationSeconds": 12 } }
        });
        let ids = (0..11).map(|_| EntityId::new_v4()).collect::<Vec<_>>();
        {
            let connection = storage.lock().unwrap();
            for (index, id) in ids.iter().enumerate() {
                let status = if index == 0 { "waiting_slot" } else { "failed" };
                connection.execute(
                    "INSERT INTO video_jobs(id,project_id,scene_id,request_id,input_json,model_id,model_revision,status,revision,created_at,updated_at)
                     VALUES (?1,?2,'scene1',?3,?4,?5,1,?6,1,?7,?7)",
                    params![id.to_string(), projects[index % 2].id.to_string(), EntityId::new_v4().to_string(), input.to_string(), model.to_string(), status, index as i64],
                ).unwrap();
            }
        }

        let first = storage.video_job_overview(0).unwrap();
        assert_eq!(
            (first.page, first.total_pages, first.jobs.len()),
            (1, 2, 10)
        );
        assert_eq!(first.jobs[0].id, ids[0]);
        assert_eq!(first.jobs[0].project_name, "First project");
        assert_eq!(first.jobs[0].mode.as_deref(), Some("i2v"));
        assert_eq!(first.jobs[0].duration_seconds, Some(12));
        assert!(
            first
                .jobs
                .iter()
                .any(|row| row.project_id == projects[1].id)
        );
        let encoded = serde_json::to_value(&first.jobs[0]).unwrap();
        assert!(encoded.get("input").is_none());
        assert_eq!(encoded["chapterTitle"], "Chapter one");

        let last = storage.video_job_overview(i64::MAX).unwrap();
        assert_eq!((last.page, last.total_pages, last.jobs.len()), (2, 2, 1));
        assert_eq!(last.jobs[0].id, ids[1]);
    }
}
