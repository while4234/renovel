//! Repair historical identity inference without rewriting immutable generation
//! inputs. Uncertain asset ownership stays in its existing library.
use super::*;
use rusqlite::Connection;
use serde_json::{Value, json};
use std::collections::HashSet;

pub(super) fn record_asset_character_origin(
    connection: &Connection,
    asset: &ImageAsset,
    original_target: Option<&str>,
    evidence: &str,
) -> Result<(), StorageError> {
    if asset.purpose != "character" {
        return Ok(());
    }
    let Some(target) = original_target else {
        return Ok(());
    };
    let target = parse_id(target)?;
    canonical_character_id(connection, asset.project_id, target)?;
    let identity_name: String = if evidence.starts_with("legacy_") {
        String::new()
    } else {
        connection.query_row("SELECT name FROM illustration_characters WHERE project_id=?1 AND id=?2 UNION ALL SELECT source_name FROM illustration_character_redirects WHERE project_id=?1 AND source_character_id=?2 LIMIT 1",
            params![asset.project_id.to_string(),target.to_string()],|row|row.get(0))?
    };
    connection.execute("INSERT OR IGNORE INTO illustration_asset_character_origins(project_id,asset_id,character_id,identity_name,evidence) VALUES(?1,?2,?3,?4,?5)",
        params![asset.project_id.to_string(),asset.id.to_string(),target.to_string(),identity_name,evidence])?;
    if evidence == "legacy_target_identity_uncertain" {
        connection.execute("UPDATE illustration_primary_portraits SET asset_id=NULL WHERE project_id=?1 AND asset_id=?2 AND EXISTS(SELECT 1 FROM illustration_asset_character_origins WHERE asset_id=?2 AND evidence='legacy_target_identity_uncertain')",params![asset.project_id.to_string(),asset.id.to_string()])?;
    }
    Ok(())
}

pub(super) fn record_manual_merge(
    connection: &Connection,
    project: EntityId,
    source: EntityId,
    target: EntityId,
) -> Result<(), StorageError> {
    let name: String = connection.query_row(
        "SELECT name FROM illustration_characters WHERE project_id=?1 AND id=?2",
        params![project.to_string(), source.to_string()],
        |row| row.get(0),
    )?;
    // The user confirmed this source identity, not every third party that may
    // share one of its ambiguous aliases. Automatic evidence still handles
    // valid aliases, with the normal ambiguity guard.
    let names = vec![name];
    connection.execute("INSERT INTO illustration_character_manual_merges(project_id,source_character_id,target_character_id,source_names_json,confirmed_at) VALUES(?1,?2,?3,?4,?5)",
        params![project.to_string(),source.to_string(),target.to_string(),encode(&names)?,now()])?;
    Ok(())
}

impl Storage {
    /// A compact, non-prose recovery receipt; the archived source evidence stays
    /// internal. UI can explain why a few historical uploads were not moved.
    pub fn illustration_identity_recovery_status(
        &self,
        project: EntityId,
    ) -> Result<Option<Value>, StorageError> {
        let connection = self.read_lock()?;
        let payload: Option<String> = connection
            .query_row(
                "SELECT payload_json FROM illustration_identity_recovery WHERE project_id=?1",
                [project.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        payload.map(|payload| {
            let value:Value=decode(&payload)?;
            let mut statement=connection.prepare("SELECT asset_id FROM illustration_asset_character_origins WHERE project_id=?1 AND evidence LIKE 'legacy_%' ORDER BY asset_id")?;
            let uncertain=statement.query_map([project.to_string()],|row|row.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?;
            let needs_confirmation:bool=connection.query_row("SELECT EXISTS(SELECT 1 FROM illustration_scene_drafts WHERE project_id=?1 AND COALESCE(json_extract(payload_json,'$.charactersConfirmed'),0)=0)",[project.to_string()],|row|row.get(0))?;
            Ok(json!({"version":1,"uncertainAssetIds":uncertain,"restoredCharacterIds":value.get("restoredCharacterIds").cloned().unwrap_or(json!([])),"requiresSceneConfirmation":needs_confirmation}))
        }).transpose()
    }

    pub fn merge_illustration_character_into(
        &self,
        project: EntityId,
        source: EntityId,
        target: EntityId,
        expected_source_revision: i64,
        expected_target_revision: i64,
    ) -> Result<(), StorageError> {
        let mut connection = self.lock()?;
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        merge_character_in_transaction(
            &transaction,
            project,
            source,
            target,
            expected_source_revision,
            expected_target_revision,
        )?;
        transaction.commit()?;
        Ok(())
    }
}

pub(super) fn merge_character_in_transaction(
    transaction: &Connection,
    project: EntityId,
    source: EntityId,
    target: EntityId,
    expected_source_revision: i64,
    expected_target_revision: i64,
) -> Result<(), StorageError> {
    if source == target {
        return Err(invalid("ILLUSTRATION_CONFLICT: 不能把角色合并到自己"));
    }
    let read = |id: EntityId| -> Result<(i64, i64, String, String, bool), StorageError> {
        transaction.query_row("SELECT c.revision,(SELECT COUNT(*) FROM illustration_character_occurrences o WHERE o.character_id=c.id),c.name,c.aliases_json,c.user_edited FROM illustration_characters c WHERE c.project_id=?1 AND c.id=?2",
                params![project.to_string(),id.to_string()], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?,row.get(4)?))).optional()?.ok_or_else(|| missing("character",id))
    };
    let from = read(source)?;
    let to = read(target)?;
    if from.0 != expected_source_revision || to.0 != expected_target_revision {
        return Err(invalid(
            "ILLUSTRATION_CONFLICT: 角色资料已变化，请刷新后重新确认合并",
        ));
    }
    if to.1 < from.1 {
        return Err(invalid(
            "ILLUSTRATION_CONFLICT: 只能合并到出现概率大于或等于当前角色的目标",
        ));
    }
    record_manual_merge(&transaction, project, source, target)?;
    let mut aliases = decode::<Vec<String>>(&to.3)?;
    aliases.extend(decode::<Vec<String>>(&from.3)?);
    aliases.push(from.2);
    aliases.retain(|name| normalize_character_name(name) != normalize_character_name(&to.2));
    aliases.sort();
    aliases.dedup();
    merge_character_identity(&transaction, project, target, source)?;
    // The displayed automatic description is one first observation. A
    // user-edited description is an explicit override and remains intact.
    let first: Option<String> = if !to.4 {
        transaction.query_row("SELECT description FROM illustration_character_occurrences WHERE character_id=?1 AND trim(description)<>'' ORDER BY chapter_order,chapter_id LIMIT 1",
                [target.to_string()], |row| row.get(0)).optional()?
    } else {
        None
    };
    transaction.execute("UPDATE illustration_characters SET aliases_json=?1,description=COALESCE(?2,description),first_chapter_order=COALESCE((SELECT MIN(chapter_order) FROM illustration_character_occurrences WHERE character_id=?3),first_chapter_order),revision=revision+1 WHERE id=?3",
            params![encode(&aliases)?,first,target.to_string()])?;
    // The transaction already moves occurrences and records the confirmed edge.
    // Source summaries did not change, so a valid index remains valid. Forcing a
    // rebuild here can reparse legacy summaries under newer naming rules and
    // create unrelated records immediately after a reviewed merge.
    Ok(())
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct LegacyCharacter {
    id: String,
    name: String,
    aliases: Vec<String>,
    description: String,
    order: i64,
    edited: bool,
}

fn current_observations(
    connection: &Connection,
    project: EntityId,
) -> Result<(Vec<CharacterObservation>, usize), StorageError> {
    let mut statement = connection.prepare(
        "SELECT c.chapter_id,c.chapter_order,v.id,v.summary_json
         FROM sources s JOIN source_revisions sr ON sr.source_id=s.id AND sr.revision=s.current_revision
         JOIN summary_runs r ON r.source_id=s.id AND r.source_revision=s.current_revision AND r.split_revision=s.current_split_revision AND r.source_hash=sr.working_blob_hash
         JOIN summary_chapters c ON c.run_id=r.id JOIN summary_revisions v ON v.id=c.current_revision_id AND v.source_hash=c.source_hash
         WHERE s.project_id=?1 AND v.summary_status IN ('succeeded','succeeded_with_review','completed') AND v.summary_json IS NOT NULL
         ORDER BY c.chapter_order,v.created_at DESC,v.id DESC")?;
    let rows = statement
        .query_map([project.to_string()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut seen = HashSet::new();
    let mut observations = Vec::new();
    for (chapter, order, revision, summary) in rows {
        let Ok(summary) = serde_json::from_str::<Value>(&summary) else {
            continue;
        };
        let Some(characters) = summary.get("characters").and_then(Value::as_array) else {
            continue;
        };
        if !seen.insert(chapter.clone()) {
            continue;
        }
        for raw in characters.iter().filter_map(Value::as_str) {
            let (name, description) = split_character_summary(raw);
            if name.trim().is_empty() {
                continue;
            }
            observations.push(CharacterObservation {
                name: name.trim().into(),
                description: description.trim().into(),
                chapter_id: chapter.clone(),
                chapter_order: order,
                summary_revision_id: parse_id(&revision)?,
            });
        }
    }
    Ok((observations, seen.len()))
}

fn read_legacy_characters(
    connection: &Connection,
    project: EntityId,
) -> Result<Vec<LegacyCharacter>, StorageError> {
    let mut statement = connection.prepare("SELECT id,name,aliases_json,description,first_chapter_order,user_edited FROM illustration_characters WHERE project_id=?1 ORDER BY first_chapter_order,id")?;
    let rows = statement
        .query_map([project.to_string()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, bool>(5)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(|(id, name, aliases, description, order, edited)| {
            Ok(LegacyCharacter {
                id,
                name,
                aliases: decode(&aliases)?,
                description,
                order,
                edited,
            })
        })
        .collect()
}

/// One transaction restores old source IDs and re-evaluates only trustworthy
/// name syntax/current summary evidence. Raw legacy records remain archived.
pub(crate) fn repair_legacy_character_identities(
    connection: &Connection,
    project: Option<EntityId>,
) -> Result<(), StorageError> {
    let projects = {
        let mut statement = connection.prepare("SELECT DISTINCT project_id FROM illustration_characters WHERE (?1 IS NULL OR project_id=?1) ORDER BY project_id")?;
        statement
            .query_map([project.map(|id| id.to_string())], |row| {
                row.get::<_, String>(0)
            })?
            .collect::<Result<Vec<_>, _>>()?
    };
    for project in projects {
        repair_project(connection, parse_id(&project)?)?;
    }
    Ok(())
}

fn repair_project(connection: &Connection, project: EntityId) -> Result<(), StorageError> {
    let done: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM illustration_identity_recovery WHERE project_id=?1)",
        [project.to_string()],
        |row| row.get(0),
    )?;
    if done {
        return Ok(());
    }
    let current = read_legacy_characters(connection, project)?;
    let redirects = {
        let mut statement=connection.prepare("SELECT source_character_id,canonical_character_id,source_name,source_aliases_json,source_description,merged_at FROM illustration_character_redirects WHERE project_id=?1 ORDER BY merged_at,source_character_id")?;
        statement
            .query_map([project.to_string()], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, i64>(5)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?
    };
    let occurrences = {
        let mut statement=connection.prepare("SELECT character_id,chapter_id,summary_revision_id,chapter_order,description FROM illustration_character_occurrences WHERE project_id=?1 ORDER BY chapter_order,chapter_id,character_id")?;
        statement
            .query_map([project.to_string()], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, String>(4)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?
    };
    let primary = {
        let mut statement=connection.prepare("SELECT character_id,asset_id FROM illustration_primary_portraits WHERE project_id=?1 ORDER BY character_id")?;
        statement
            .query_map([project.to_string()], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?
    };
    connection.execute("INSERT INTO illustration_identity_recovery(project_id,recovery_version,payload_json) VALUES(?1,1,?2)",params![project.to_string(),encode(&json!({"projectId":project,"characters":current,"redirects":redirects,"occurrences":occurrences,"primaryPortraits":primary,"note":"Historical merge intent was not recorded; uncertain ownership is retained, never inferred from pixels."}))?])?;

    // Old reconciliation chose the surviving ID separately from its display
    // name. A source snapshot with the keeper's current name can therefore mean
    // the keeper was renamed from another person. Its ID alone is insufficient.
    let (observations, total) = current_observations(connection, project)?;
    let trusted_identities = current
        .iter()
        .map(|row| parse_character_identity(&row.name, &row.description))
        .chain(
            redirects
                .iter()
                .map(|(_, _, name, _, description, _)| parse_character_identity(name, description)),
        )
        .chain(
            observations
                .iter()
                .map(|row| parse_character_identity(&row.name, &row.description)),
        )
        .collect::<Vec<_>>();
    let mut claims = HashMap::<String, HashSet<String>>::new();
    for identity in &trusted_identities {
        for alias in &identity.aliases {
            claims
                .entry(normalize_character_name(alias))
                .or_default()
                .insert(normalize_character_name(&identity.name));
        }
    }
    let mut edges = HashMap::<String, HashSet<String>>::new();
    for identity in &trusted_identities {
        let name = normalize_character_name(&identity.name);
        for alias in &identity.aliases {
            let alias = normalize_character_name(alias);
            if claims.get(&alias).is_some_and(|sources| sources.len() == 1) {
                edges.entry(name.clone()).or_default().insert(alias.clone());
                edges.entry(alias).or_default().insert(name.clone());
            }
        }
    }
    let related = |from: &str, to: &str| {
        let mut pending = vec![from.to_owned()];
        let mut seen = HashSet::new();
        while let Some(name) = pending.pop() {
            if name == to {
                return true;
            }
            if seen.insert(name.clone()) {
                pending.extend(edges.get(&name).into_iter().flatten().cloned());
            }
        }
        false
    };
    let mut uncertain_keepers = redirects
        .iter()
        .filter_map(|(_, target, name, _, _, _)| {
            let keeper = current.iter().find(|row| &row.id == target)?;
            (normalize_character_name(&parse_character_identity(name, "").name)
                == normalize_character_name(&parse_character_identity(&keeper.name, "").name))
            .then(|| target.clone())
        })
        .collect::<HashSet<_>>();
    // The same ID/name replacement also happened when a new observation was
    // merged into an existing row, producing no redirect at all. A different
    // old alias without independent explicit evidence signals that uncertainty;
    // it does not authorize creating or assigning a person from that alias.
    for keeper in &current {
        let name = normalize_character_name(&parse_character_identity(&keeper.name, "").name);
        if keeper.aliases.iter().any(|alias| {
            let alias = normalize_character_name(&parse_character_identity(alias, "").name);
            !alias.is_empty() && alias != name && !related(&name, &alias)
        }) {
            uncertain_keepers.insert(keeper.id.clone());
        }
    }

    // Freeze original asset targets before altering redirects or ownership.
    let assets = {
        let mut statement = connection.prepare(
            "SELECT payload_json FROM image_assets WHERE project_id=?1 AND purpose='character'",
        )?;
        statement
            .query_map([project.to_string()], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?
    };
    for payload in &assets {
        let asset: ImageAsset = decode(payload)?;
        let job: Option<String> = connection.query_row("SELECT payload_json FROM image_generation_jobs WHERE project_id=?1 AND asset_id=?2",params![project.to_string(),asset.id.to_string()],|row|row.get(0)).optional()?;
        let frozen = job
            .as_deref()
            .map(decode::<ImageGenerationJob>)
            .transpose()?
            .and_then(|job| job.request.input.target_id);
        let draft = if frozen.is_none() {
            asset.prompt_draft_id.map(|id|connection.query_row("SELECT payload_json FROM image_prompt_drafts WHERE project_id=?1 AND id=?2",params![project.to_string(),id.to_string()],|row|row.get::<_,String>(0)).optional()).transpose()?.flatten().as_deref().map(decode::<ImagePromptDraft>).transpose()?.and_then(|draft|draft.target_id)
        } else {
            None
        };
        let (target, evidence) = if let Some(target) = frozen.or(draft) {
            let evidence = if uncertain_keepers.contains(&target) {
                "legacy_target_identity_uncertain"
            } else {
                "frozen_generation_target"
            };
            (Some(target), evidence)
        } else {
            let evidence = if asset
                .target_id
                .as_ref()
                .is_some_and(|target| uncertain_keepers.contains(target))
            {
                "legacy_target_identity_uncertain"
            } else {
                "legacy_current_owner_uncertain"
            };
            (asset.target_id.clone(), evidence)
        };
        if let Some(target) = target {
            if parse_id(&target)
                .ok()
                .is_some_and(|id| canonical_character_id(connection, project, id).is_ok())
            {
                record_asset_character_origin(connection, &asset, Some(&target), evidence)?;
            }
        }
    }

    let uncertain_jobs = {
        let mut statement=connection.prepare("SELECT id,json_extract(payload_json,'$.request.targetId') FROM image_generation_jobs WHERE project_id=?1 AND status IN ('queued','sent','running','unknown')")?;
        statement
            .query_map([project.to_string()], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|(_, target)| {
                target
                    .as_ref()
                    .is_some_and(|id| uncertain_keepers.contains(id))
            })
            .map(|(id, _)| id)
            .collect::<Vec<_>>()
    };
    connection.execute("UPDATE illustration_identity_recovery SET payload_json=json_set(payload_json,'$.uncertainKeeperIds',json(?1),'$.uncertainJobIds',json(?2)) WHERE project_id=?3",params![encode(&uncertain_keepers)?,encode(&uncertain_jobs)?,project.to_string()])?;
    let mut restored = current.clone();
    for (id, target, name, aliases, description, _) in &redirects {
        restored.push(LegacyCharacter {
            id: id.clone(),
            name: name.clone(),
            aliases: decode(aliases)?,
            description: description.clone(),
            order: current
                .iter()
                .find(|c| &c.id == target)
                .map_or(0, |c| c.order),
            edited: false,
        });
    }
    // Do not manufacture identities from legacy aliases: those strings are
    // precisely the contaminated output being repaired. A person collapsed
    // before ever receiving a row is recreated only from a real summary name.
    connection.execute(
        "DELETE FROM illustration_character_redirects WHERE project_id=?1",
        [project.to_string()],
    )?;
    for item in &restored {
        // Do not promote pre-27 automatic aliases back to merge evidence.
        connection.execute("INSERT INTO illustration_characters(id,project_id,name,name_key,aliases_json,description,first_chapter_order,user_edited) VALUES(?1,?2,?3,?4,'[]',?5,?6,?7) ON CONFLICT(id) DO UPDATE SET aliases_json='[]',revision=revision+1",
            params![item.id,project.to_string(),item.name,format!("recovery:{}",item.id),item.description,item.order,item.edited])?;
    }
    let identities =
        super::identities::reconcile_character_identities(connection, project, &observations)?;
    if !observations.is_empty() {
        connection.execute(
            "DELETE FROM illustration_character_occurrences WHERE project_id=?1",
            [project.to_string()],
        )?;
        for row in &observations {
            if let Some(id) = identities.get(&normalize_character_name(&row.name)) {
                connection.execute("INSERT OR IGNORE INTO illustration_character_occurrences VALUES(?1,?2,?3,?4,?5,?6)",params![project.to_string(),id.to_string(),row.chapter_id,row.summary_revision_id.to_string(),row.chapter_order,observation_description(row)])?;
            }
        }
        connection.execute("INSERT INTO illustration_project_state(project_id,summarized_chapters) VALUES(?1,?2) ON CONFLICT(project_id) DO UPDATE SET summarized_chapters=excluded.summarized_chapters",params![project.to_string(),total as i64])?;
    }
    // Restore only owners supported by the frozen original request/target.
    for payload in assets {
        let mut asset: ImageAsset = decode(&payload)?;
        let origin:Option<(String,String)> = connection.query_row("SELECT character_id,evidence FROM illustration_asset_character_origins WHERE asset_id=?1",[asset.id.to_string()],|row|Ok((row.get(0)?,row.get(1)?))).optional()?;
        if let Some((origin, evidence)) = origin {
            if !evidence.starts_with("legacy_") {
                if let Ok(target) = canonical_character_id(connection, project, parse_id(&origin)?)
                {
                    asset.target_id = Some(target.to_string());
                    connection.execute(
                        "UPDATE image_assets SET target_id=?1,payload_json=?2 WHERE id=?3",
                        params![asset.target_id, encode(&asset)?, asset.id.to_string()],
                    )?;
                }
            }
        }
    }
    // A primary follows its proven portrait owner; explicit NULL stays sticky.
    for (old, asset) in primary {
        let Some(asset) = asset else {
            continue;
        };
        let target: Option<String> = connection
            .query_row(
                "SELECT target_id FROM image_assets WHERE id=?1 AND project_id=?2",
                params![asset, project.to_string()],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        if let Some(target) = target {
            let old = canonical_character_id(connection, project, parse_id(&old)?)?.to_string();
            if old != target {
                connection.execute("UPDATE illustration_primary_portraits SET asset_id=NULL WHERE character_id=?1 AND asset_id=?2",params![old,asset])?;
                connection.execute(
                    "INSERT OR IGNORE INTO illustration_primary_portraits VALUES(?1,?2,?3)",
                    params![project.to_string(), target, asset],
                )?;
            }
        }
    }
    // Do not silently select an image whose old keeper identity was overwritten.
    // A NULL row prevents the first-portrait backfill from undoing this decision.
    connection.execute("UPDATE illustration_primary_portraits SET asset_id=NULL WHERE project_id=?1 AND asset_id IN (SELECT asset_id FROM illustration_asset_character_origins WHERE project_id=?1 AND evidence='legacy_target_identity_uncertain')",[project.to_string()])?;
    backfill_primary_portraits(connection, Some(project))?;
    // A previously collapsed selection cannot reveal which person the user
    // meant. Preserve its text, but require confirmation against fresh matches.
    if !current.is_empty() {
        connection.execute("UPDATE illustration_scene_drafts SET revision=revision+1,payload_json=json_set(payload_json,'$.charactersConfirmed',json('false'),'$.revision',revision+1) WHERE project_id=?1",[project.to_string()])?;
    }
    let uncertain = {
        let mut statement=connection.prepare("SELECT asset_id FROM illustration_asset_character_origins WHERE project_id=?1 AND evidence LIKE 'legacy_%' ORDER BY asset_id")?;
        statement
            .query_map([project.to_string()], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?
    };
    let restored_ids = read_legacy_characters(connection, project)?
        .into_iter()
        .filter(|row| !current.iter().any(|old| old.id == row.id))
        .map(|row| row.id)
        .collect::<Vec<_>>();
    connection.execute("UPDATE illustration_identity_recovery SET payload_json=json_set(payload_json,'$.uncertainAssetIds',json(?1),'$.restoredCharacterIds',json(?2),'$.requiresSceneConfirmation',json(?3)) WHERE project_id=?4",
        params![encode(&uncertain)?,encode(&restored_ids)?,encode(&!current.is_empty())?,project.to_string()])?;
    connection.execute(
        "DELETE FROM illustration_character_index_cache WHERE project_id=?1",
        [project.to_string()],
    )?;
    Ok(())
}
