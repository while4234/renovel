//! Durable analysis checkpoints and atomic application of reviewed identities.
use super::*;
use rusqlite::{Connection, TransactionBehavior};
use std::collections::HashSet;

pub(crate) fn ensure_schema(connection: &Connection) -> Result<(), rusqlite::Error> {
    connection.execute_batch("CREATE TABLE IF NOT EXISTS character_merge_analyses (
      id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
      request_id TEXT NOT NULL, status TEXT NOT NULL, revision INTEGER NOT NULL,
      payload_json TEXT NOT NULL, before_json TEXT, created_at INTEGER NOT NULL,
      UNIQUE(project_id,request_id));
      CREATE INDEX IF NOT EXISTS character_merge_analysis_project ON character_merge_analyses(project_id,created_at);
      CREATE UNIQUE INDEX IF NOT EXISTS character_merge_analysis_active ON character_merge_analyses(project_id) WHERE status='running';")
}

fn conflict(message: &str) -> StorageError {
    invalid(&format!("ILLUSTRATION_CONFLICT: {message}"))
}

fn read(
    connection: &Connection,
    project: EntityId,
    id: EntityId,
) -> Result<CharacterMergeAnalysis, StorageError> {
    let payload: Option<String> = connection
        .query_row(
            "SELECT payload_json FROM character_merge_analyses WHERE project_id=?1 AND id=?2",
            params![project.to_string(), id.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    payload
        .ok_or_else(|| missing("character merge analysis", id))
        .and_then(|value| decode(&value))
}

fn write(connection: &Connection, run: &mut CharacterMergeAnalysis) -> Result<(), StorageError> {
    let previous = run.revision;
    run.revision += 1;
    let changed = connection.execute("UPDATE character_merge_analyses SET status=?1,revision=?2,payload_json=?3 WHERE project_id=?4 AND id=?5 AND revision=?6", params![run.status,run.revision,encode(run)?,run.project_id.to_string(),run.id.to_string(),previous])?;
    if changed != 1 {
        return Err(conflict("合并分析已更新，请重新载入。"));
    }
    Ok(())
}

fn validate_snapshot(
    connection: &Connection,
    run: &CharacterMergeAnalysis,
) -> Result<(), StorageError> {
    if character_source_signature(connection, run.project_id)? != run.source_signature {
        return Err(conflict("章节总结已变化，请重新分析角色；本次没有合并。"));
    }
    let count: i64 = connection.query_row(
        "SELECT COUNT(*) FROM illustration_characters WHERE project_id=?1",
        [run.project_id.to_string()],
        |row| row.get(0),
    )?;
    if count != run.project_character_count.max(run.cards.len()) as i64 {
        return Err(conflict("角色列表已变化，请重新分析。"));
    }
    for card in &run.cards {
        let current: Option<(i64,i64)> = connection.query_row("SELECT revision,(SELECT COUNT(*) FROM illustration_character_occurrences WHERE character_id=c.id) FROM illustration_characters c WHERE project_id=?1 AND id=?2",params![run.project_id.to_string(),card.character.id.to_string()],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
        if current
            != Some((
                card.character.revision,
                card.character.appearance_chapters as i64,
            ))
        {
            return Err(conflict(
                "角色资料或出现次数已变化，请重新分析；本次没有合并。",
            ));
        }
    }
    Ok(())
}

fn validate_selection(
    run: &CharacterMergeAnalysis,
    selected: &[EntityId],
) -> Result<(), StorageError> {
    let mut sources = HashSet::new();
    if run.proposals.iter().any(|edge| {
        edge.source >= run.cards.len()
            || edge.target >= run.cards.len()
            || edge.source == edge.target
            || !sources.insert(edge.source)
    }) {
        return Err(conflict("合并建议的角色映射无效，请重新分析。"));
    }
    if run
        .proposals
        .iter()
        .any(|edge| sources.contains(&edge.target))
    {
        return Err(conflict("合并建议包含链式目标，请重新分析。"));
    }
    let allowed = run
        .proposals
        .iter()
        .map(|edge| run.cards[edge.source].character.id)
        .collect::<HashSet<_>>();
    let requested = selected.iter().copied().collect::<HashSet<_>>();
    if requested.len() != selected.len() || !requested.is_subset(&allowed) {
        return Err(conflict("所选角色不属于当前合并建议。"));
    }
    Ok(())
}

/// Local recovery material contains only mutable identity-owned rows, no credentials.
fn before_image(connection: &Connection, project: EntityId) -> Result<String, StorageError> {
    let mut snapshot = serde_json::Map::new();
    for table in [
        "illustration_characters",
        "illustration_character_occurrences",
        "illustration_character_redirects",
        "illustration_character_manual_merges",
        "illustration_primary_portraits",
        "image_assets",
        "illustration_scene_drafts",
        "illustration_scene_characters",
    ] {
        let mut statement =
            connection.prepare(&format!("SELECT * FROM {table} WHERE project_id=?1"))?;
        let columns = statement
            .column_names()
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>();
        let values = statement
            .query_map([project.to_string()], |row| {
                let mut value = serde_json::Map::new();
                for (index, name) in columns.iter().enumerate() {
                    use rusqlite::types::ValueRef;
                    value.insert(
                        name.clone(),
                        match row.get_ref(index)? {
                            ValueRef::Null => serde_json::Value::Null,
                            ValueRef::Integer(n) => n.into(),
                            ValueRef::Real(n) => serde_json::json!(n),
                            ValueRef::Text(s) => String::from_utf8_lossy(s).into_owned().into(),
                            ValueRef::Blob(_) => return Err(rusqlite::Error::InvalidQuery),
                        },
                    );
                }
                Ok(serde_json::Value::Object(value))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        snapshot.insert(table.into(), values.into());
    }
    encode(&snapshot)
}

impl Storage {
    pub fn character_merge_cards(
        &self,
        project: EntityId,
    ) -> Result<Vec<CharacterMergeCard>, StorageError> {
        let characters = self.list_illustration_characters(project)?;
        let connection = self.read_lock()?;
        let mut statement = connection.prepare("SELECT chapter_id,chapter_order,description FROM illustration_character_occurrences WHERE character_id=?1 ORDER BY chapter_order,chapter_id")?;
        characters
            .into_iter()
            .enumerate()
            .map(|(index, character)| {
                let observations = statement
                    .query_map([character.id.to_string()], |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, i64>(1)?,
                            row.get::<_, String>(2)?,
                        ))
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                let mut seen = HashSet::new();
                let mut chosen = Vec::new();
                // Earliest and latest distinct descriptions, then intermediate evidence.
                for position in [Some(0), observations.len().checked_sub(1)]
                    .into_iter()
                    .flatten()
                    .chain(0..observations.len())
                {
                    if let Some((chapter_id, chapter_order, description)) =
                        observations.get(position)
                    {
                        if !description.trim().is_empty() && seen.insert(description.clone()) {
                            chosen.push(CharacterMergeEvidence {
                                id: format!("{index}:{}", chosen.len()),
                                chapter_id: chapter_id.clone(),
                                chapter_order: *chapter_order,
                                description: description.clone(),
                            });
                            if chosen.len() == 4 {
                                break;
                            }
                        }
                    }
                }
                Ok(CharacterMergeCard {
                    character,
                    evidence: chosen,
                })
            })
            .collect()
    }

    pub fn latest_character_merge_analysis(
        &self,
        project: EntityId,
    ) -> Result<Option<CharacterMergeAnalysis>, StorageError> {
        let connection = self.read_lock()?;
        let payload:Option<String>=connection.query_row("SELECT payload_json FROM character_merge_analyses WHERE project_id=?1 ORDER BY created_at DESC,rowid DESC LIMIT 1",[project.to_string()],|r|r.get(0)).optional()?;
        payload.map(|value| decode(&value)).transpose()
    }

    pub fn character_merge_analysis(
        &self,
        project: EntityId,
        id: EntityId,
    ) -> Result<CharacterMergeAnalysis, StorageError> {
        read(&*self.read_lock()?, project, id)
    }
    pub fn validate_character_merge_analysis(
        &self,
        run: &CharacterMergeAnalysis,
    ) -> Result<(), StorageError> {
        validate_snapshot(&*self.read_lock()?, run)
    }

    pub fn create_character_merge_analysis(
        &self,
        run: CharacterMergeAnalysis,
    ) -> Result<CharacterMergeAnalysis, StorageError> {
        let mut connection = self.lock()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing:Option<String>=tx.query_row("SELECT payload_json FROM character_merge_analyses WHERE project_id=?1 AND (request_id=?2 OR status='running') ORDER BY rowid DESC LIMIT 1",params![run.project_id.to_string(),run.request_id],|r|r.get(0)).optional()?;
        if let Some(payload) = existing {
            return decode(&payload);
        }
        validate_snapshot(&tx, &run)?;
        tx.execute("INSERT INTO character_merge_analyses(id,project_id,request_id,status,revision,payload_json,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7)",params![run.id.to_string(),run.project_id.to_string(),run.request_id,run.status,run.revision,encode(&run)?,run.created_at])?;
        tx.commit()?;
        Ok(run)
    }

    pub fn save_character_merge_analysis(
        &self,
        run: &mut CharacterMergeAnalysis,
    ) -> Result<(), StorageError> {
        write(&*self.lock()?, run)
    }

    pub fn recover_character_merge_analyses(&self) -> Result<usize, StorageError> {
        let connection = self.lock()?;
        let rows = {
            let mut s = connection.prepare(
                "SELECT payload_json FROM character_merge_analyses WHERE status='running'",
            )?;
            s.query_map([], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?
        };
        for payload in &rows {
            let mut run: CharacterMergeAnalysis = decode(payload)?;
            run.status = "paused".into();
            run.error_message = Some("程序已重启，已保存完成批次，可继续分析。".into());
            write(&connection, &mut run)?;
        }
        Ok(rows.len())
    }

    pub fn select_character_merge_proposals(
        &self,
        project: EntityId,
        id: EntityId,
        selected: Vec<EntityId>,
    ) -> Result<CharacterMergeAnalysis, StorageError> {
        let connection = self.lock()?;
        let mut run = read(&connection, project, id)?;
        if run.status != "ready" {
            return Err(conflict("当前分析尚不可审查。"));
        }
        validate_selection(&run, &selected)?;
        run.selected_source_ids = selected;
        write(&connection, &mut run)?;
        Ok(run)
    }

    pub fn apply_character_merge_analysis(
        &self,
        project: EntityId,
        id: EntityId,
        selected: Vec<EntityId>,
    ) -> Result<CharacterMergeAnalysis, StorageError> {
        let mut connection = self.lock()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut run = read(&tx, project, id)?;
        if run.status == "applied" {
            if run
                .applied_source_ids
                .iter()
                .copied()
                .collect::<HashSet<_>>()
                == selected.iter().copied().collect()
            {
                return Ok(run);
            }
            return Err(conflict("本次合并已执行，请刷新结果。"));
        }
        if run.status != "ready" || selected.is_empty() {
            return Err(conflict("请选择已经分析完成的合并建议。"));
        }
        validate_selection(&run, &selected)?;
        validate_snapshot(&tx, &run)?;
        let chosen = selected.iter().copied().collect::<HashSet<_>>();
        let edges = run
            .proposals
            .iter()
            .filter(|edge| chosen.contains(&run.cards[edge.source].character.id))
            .collect::<Vec<_>>();
        if edges.iter().any(|edge| {
            edge.source == edge.target || chosen.contains(&run.cards[edge.target].character.id)
        }) {
            return Err(conflict("合并建议包含循环或链式目标。"));
        }
        let backup = before_image(&tx, project)?;
        tx.execute(
            "UPDATE character_merge_analyses SET before_json=?1 WHERE id=?2",
            params![backup, id.to_string()],
        )?;
        for edge in edges {
            let source = &run.cards[edge.source].character;
            let target = &run.cards[edge.target].character;
            let revision: i64 = tx.query_row(
                "SELECT revision FROM illustration_characters WHERE project_id=?1 AND id=?2",
                params![project.to_string(), target.id.to_string()],
                |r| r.get(0),
            )?;
            identity_recovery::merge_character_in_transaction(
                &tx,
                project,
                source.id,
                target.id,
                source.revision,
                revision,
            )?;
        }
        run.status = "applied".into();
        run.selected_source_ids = selected.clone();
        run.applied_source_ids = selected;
        write(&tx, &mut run)?;
        tx.commit()?;
        Ok(run)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn fixture() -> (TempDir, Storage, CharacterMergeAnalysis) {
        let directory = TempDir::new().unwrap();
        let store = Storage::open(
            directory.path().join("book.db"),
            directory.path().join("blobs"),
        )
        .unwrap();
        let project = store.create_project("Merge transaction").unwrap().id;
        let source = store.create_source(project).unwrap();
        store
            .append_source_revision(source.id, 0, b"source", "UTF-8")
            .unwrap();
        let mut observations = Vec::new();
        for (name, chapters) in [
            ("主名", vec![0, 1, 2]),
            ("别称甲", vec![0, 3]),
            ("别称乙", vec![1, 4]),
        ] {
            for chapter in chapters {
                observations.push(CharacterObservation {
                    name: name.into(),
                    description: format!("{name}的资料"),
                    chapter_id: format!("chapter-{chapter}"),
                    chapter_order: chapter,
                    summary_revision_id: EntityId::new_v4(),
                });
            }
        }
        store
            .refresh_illustration_characters(project, &observations, 5)
            .unwrap();
        let cards = store.character_merge_cards(project).unwrap();
        let run = CharacterMergeAnalysis {
            id: EntityId::new_v4(),
            project_id: project,
            request_id: "request".into(),
            revision: 1,
            model_id: EntityId::new_v4(),
            model_revision: 1,
            model_name: "summary model".into(),
            tokenizer: "o200k_base".into(),
            input_token_limit: 50_000,
            minimum_appearance_percent: 0.0,
            project_character_count: cards.len(),
            source_signature: store
                .illustration_character_source_signature(project)
                .unwrap(),
            status: "running".into(),
            stage: "verify".into(),
            error_message: None,
            cards,
            batches: vec![],
            proposals: vec![],
            selected_source_ids: vec![],
            applied_source_ids: vec![],
            created_at: 1,
        };
        let mut run = store.create_character_merge_analysis(run).unwrap();
        run.proposals = (1..3)
            .map(|source| CharacterMergeEdge {
                source,
                target: 0,
                reason: "两边明确提到同一个身份".into(),
                evidence_ids: vec![format!("{source}:profile"), "0:profile".into()],
            })
            .collect();
        run.status = "ready".into();
        run.selected_source_ids = run.cards[1..]
            .iter()
            .map(|card| card.character.id)
            .collect();
        store.save_character_merge_analysis(&mut run).unwrap();
        (directory, store, run)
    }

    #[test]
    fn subset_snapshot_preserves_nonparticipants_and_old_drafts_decode_as_all_characters() {
        let (_directory, store, mut run) = fixture();
        let omitted = run.cards.pop().unwrap().character.id;
        run.proposals.retain(|edge| edge.source < run.cards.len());
        run.selected_source_ids.retain(|id| *id != omitted);
        store.save_character_merge_analysis(&mut run).unwrap();
        let applied = store
            .apply_character_merge_analysis(run.project_id, run.id, run.selected_source_ids.clone())
            .unwrap();
        assert_eq!(applied.applied_source_ids.len(), 1);
        assert!(
            store
                .list_illustration_characters(run.project_id)
                .unwrap()
                .iter()
                .any(|card| card.id == omitted)
        );
        let mut legacy = serde_json::to_value(&run).unwrap();
        legacy
            .as_object_mut()
            .unwrap()
            .remove("minimumAppearancePercent");
        legacy
            .as_object_mut()
            .unwrap()
            .remove("projectCharacterCount");
        legacy.as_object_mut().unwrap().remove("inputTokenLimit");
        let legacy: CharacterMergeAnalysis = serde_json::from_value(legacy).unwrap();
        assert_eq!(legacy.minimum_appearance_percent, 0.0);
        assert_eq!(legacy.project_character_count, 0);
        assert_eq!(legacy.input_token_limit, 10_000);
    }

    #[test]
    fn selected_aliases_apply_atomically_with_deduplicated_chapters_and_retry() {
        let (directory, store, run) = fixture();
        let target = run.cards[0].character.id;
        let source = run.cards[1].character.id;
        let untouched = run.cards[2].character.id;
        store
            .select_character_merge_proposals(run.project_id, run.id, vec![source])
            .unwrap();
        let applied = store
            .apply_character_merge_analysis(run.project_id, run.id, vec![source])
            .unwrap();
        assert_eq!(applied.status, "applied");
        let characters = store.list_illustration_characters(run.project_id).unwrap();
        assert_eq!(characters.len(), 2);
        assert_eq!(
            characters
                .iter()
                .find(|c| c.id == target)
                .unwrap()
                .appearance_chapters,
            4
        );
        assert!(characters.iter().any(|c| c.id == untouched));
        assert_eq!(
            store
                .canonical_illustration_character_id(run.project_id, source)
                .unwrap(),
            target
        );
        let revision = applied.revision;
        assert_eq!(
            store
                .apply_character_merge_analysis(run.project_id, run.id, vec![source])
                .unwrap()
                .revision,
            revision
        );
        let backup: String = store
            .lock()
            .unwrap()
            .query_row(
                "SELECT before_json FROM character_merge_analyses WHERE id=?1",
                [run.id.to_string()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&backup).unwrap()["illustration_characters"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        drop(store);
        let reopened = Storage::open(
            directory.path().join("book.db"),
            directory.path().join("blobs"),
        )
        .unwrap();
        assert_eq!(
            reopened
                .character_merge_analysis(run.project_id, run.id)
                .unwrap()
                .applied_source_ids,
            vec![source]
        );
        assert_eq!(
            reopened
                .list_illustration_characters(run.project_id)
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn stale_snapshot_unknown_selection_and_other_project_never_mutate_characters() {
        let (_directory, store, run) = fixture();
        assert!(
            store
                .apply_character_merge_analysis(run.project_id, run.id, vec![EntityId::new_v4()])
                .is_err()
        );
        assert!(
            store
                .character_merge_analysis(EntityId::new_v4(), run.id)
                .is_err()
        );
        let id = run.cards[2].character.id;
        store
            .lock()
            .unwrap()
            .execute(
                "UPDATE illustration_characters SET revision=revision+1 WHERE id=?1",
                [id.to_string()],
            )
            .unwrap();
        assert!(
            store
                .apply_character_merge_analysis(
                    run.project_id,
                    run.id,
                    run.selected_source_ids.clone()
                )
                .is_err()
        );
        assert_eq!(
            store
                .list_illustration_characters(run.project_id)
                .unwrap()
                .len(),
            3
        );
        assert!(
            store
                .illustration_character_redirects(run.project_id)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            store
                .character_merge_analysis(run.project_id, run.id)
                .unwrap()
                .status,
            "ready"
        );
    }

    #[test]
    fn malformed_graphs_and_late_failure_roll_back_the_whole_transaction() {
        let (_directory, store, mut run) = fixture();
        run.proposals[1].source = run.proposals[0].source;
        store.save_character_merge_analysis(&mut run).unwrap();
        assert!(
            store
                .apply_character_merge_analysis(
                    run.project_id,
                    run.id,
                    run.selected_source_ids.clone()
                )
                .is_err()
        );
        run.proposals[1].source = 2;
        store.save_character_merge_analysis(&mut run).unwrap();
        let second = run.cards[2].character.id;
        store.lock().unwrap().execute_batch(&format!("CREATE TRIGGER fail_second_merge BEFORE DELETE ON illustration_characters WHEN OLD.id='{second}' BEGIN SELECT RAISE(ABORT,'simulated second row failure'); END;")).unwrap();
        assert!(
            store
                .apply_character_merge_analysis(
                    run.project_id,
                    run.id,
                    run.selected_source_ids.clone()
                )
                .is_err()
        );
        assert_eq!(
            store
                .list_illustration_characters(run.project_id)
                .unwrap()
                .len(),
            3
        );
        assert!(
            store
                .illustration_character_redirects(run.project_id)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn restart_pauses_work_and_preserves_completed_batches() {
        let (directory, store, mut run) = fixture();
        run.input_token_limit = 100_000;
        run.status = "running".into();
        run.batches.push(CharacterMergeBatch {
            stage: "discover".into(),
            character_indices: vec![0, 1],
            pairs: vec![],
            status: "completed".into(),
            input_tokens: 500,
            reported_input_tokens: Some(450),
            reported_cached_input_tokens: None,
            cache_ratio_bps: None,
            cache_key_hash: None,
            attempts: 1,
            edges: vec![],
        });
        store.save_character_merge_analysis(&mut run).unwrap();
        assert!(store.delete_project(run.project_id).is_err());
        drop(store);
        let reopened = Storage::open(
            directory.path().join("book.db"),
            directory.path().join("blobs"),
        )
        .unwrap();
        assert_eq!(reopened.recover_character_merge_analyses().unwrap(), 1);
        let recovered = reopened
            .character_merge_analysis(run.project_id, run.id)
            .unwrap();
        assert_eq!(recovered.status, "paused");
        assert_eq!(recovered.batches[0].status, "completed");
        assert_eq!(recovered.input_token_limit, 100_000);
        assert_eq!(recovered.model_id, run.model_id);
        assert_eq!(recovered.model_revision, run.model_revision);
    }
}
