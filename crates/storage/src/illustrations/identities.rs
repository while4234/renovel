//! Identity reconciliation changes current ownership, never frozen generation inputs.
use super::*;
use rusqlite::Connection;
use std::collections::{BTreeMap, HashSet};

#[derive(Clone)]
struct IdentityNode {
    id: Option<EntityId>,
    raw_name: String,
    identity: CharacterIdentity,
    aliases: Vec<String>,
    description: String,
    order: i64,
    user_edited: bool,
    has_primary: bool,
}

fn existing_nodes(
    connection: &Connection,
    project: EntityId,
) -> Result<Vec<IdentityNode>, StorageError> {
    let mut statement = connection.prepare(
        "SELECT c.id,c.name,c.aliases_json,c.description,c.first_chapter_order,c.user_edited,p.asset_id
         FROM illustration_characters c LEFT JOIN illustration_primary_portraits p ON p.character_id=c.id
         WHERE c.project_id=?1 ORDER BY c.first_chapter_order,c.id")?;
    let rows = statement
        .query_map([project.to_string()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, bool>(5)?,
                row.get::<_, Option<String>>(6)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(
            |(id, name, aliases, description, order, user_edited, primary)| {
                // Persisted aliases are already identity names, not fresh
                // summary syntax. Re-parsing them made legacy pollution grow.
                let aliases = decode::<Vec<String>>(&aliases)?;
                Ok(IdentityNode {
                    id: Some(parse_id(&id)?),
                    identity: parse_character_identity(&name, &description),
                    raw_name: name,
                    aliases,
                    description,
                    order,
                    user_edited,
                    has_primary: primary.is_some(),
                })
            },
        )
        .collect()
}

fn root(parents: &mut [usize], index: usize) -> usize {
    if parents[index] != index {
        parents[index] = root(parents, parents[index]);
    }
    parents[index]
}

/// Deterministic union of exact normalized names and explicit alias evidence.
/// Existing edited records win, then an existing selected primary, then earliest
/// appearance/UUID. A competing primary remains an ordinary preserved asset.
pub(crate) fn reconcile_character_identities(
    connection: &Connection,
    project: EntityId,
    observations: &[CharacterObservation],
) -> Result<HashMap<String, EntityId>, StorageError> {
    let mut nodes = existing_nodes(connection, project)?;
    nodes.extend(
        observations
            .iter()
            .filter(|row| !row.name.trim().is_empty())
            .map(|row| IdentityNode {
                id: None,
                raw_name: row.name.clone(),
                identity: parse_character_identity(&row.name, &row.description),
                aliases: Vec::new(),
                description: observation_description(row),
                order: row.chapter_order,
                user_edited: false,
                has_primary: false,
            }),
    );
    let mut name_chapters = HashMap::<String, HashSet<&str>>::new();
    for observation in observations {
        let identity = parse_character_identity(&observation.name, &observation.description);
        name_chapters
            .entry(normalize_character_name(&identity.name))
            .or_default()
            .insert(&observation.chapter_id);
    }
    let mut parents = (0..nodes.len()).collect::<Vec<_>>();
    let mut owners = HashMap::new();
    for (index, node) in nodes.iter().enumerate() {
        let key = normalize_character_name(&node.identity.name);
        if let Some(previous) = owners.insert(key, index) {
            let left = root(&mut parents, index);
            let right = root(&mut parents, previous);
            parents[left] = right;
        }
    }
    // A shared alias claimed by distinct primary names is ambiguous. It must
    // not connect those people transitively merely because the spelling matches.
    let mut claims = HashMap::<String, HashSet<String>>::new();
    for node in &nodes {
        for alias in node.identity.aliases.iter().chain(node.aliases.iter()) {
            claims
                .entry(normalize_character_name(alias))
                .or_default()
                .insert(normalize_character_name(&node.identity.name));
        }
    }
    for (index, node) in nodes.iter().enumerate() {
        for alias in node.identity.aliases.iter().chain(node.aliases.iter()) {
            let key = normalize_character_name(alias);
            if claims.get(&key).is_some_and(|sources| sources.len() == 1) {
                if let Some(previous) = owners.get(&key) {
                    let left = root(&mut parents, index);
                    let right = root(&mut parents, *previous);
                    parents[left] = right;
                }
            }
        }
    }
    // User-confirmed edges are authoritative and survive source-summary edits.
    let manual_targets = apply_manual_identity_edges(connection, project, &nodes, &mut parents)?;
    let mut groups = BTreeMap::<usize, Vec<usize>>::new();
    for index in 0..nodes.len() {
        groups
            .entry(root(&mut parents, index))
            .or_default()
            .push(index);
    }
    let mut identities = HashMap::new();
    for members in groups.values() {
        let mut existing = members
            .iter()
            .copied()
            .filter(|index| nodes[*index].id.is_some())
            .collect::<Vec<_>>();
        existing.sort_by_key(|index| {
            let node = &nodes[*index];
            (
                std::cmp::Reverse(manual_targets.contains(&node.id.unwrap())),
                std::cmp::Reverse(node.user_edited),
                std::cmp::Reverse(node.has_primary),
                node.order,
                node.id,
            )
        });
        let keeper = existing.first().map(|index| &nodes[*index]);
        let id = keeper
            .and_then(|node| node.id)
            .unwrap_or_else(EntityId::new_v4);
        let preferred = if keeper.is_some_and(|node| {
            node.user_edited || node.id.is_some_and(|id| manual_targets.contains(&id))
        }) {
            keeper.unwrap()
        } else {
            members
                .iter()
                .map(|index| &nodes[*index])
                .min_by_key(|node| {
                    (
                        std::cmp::Reverse(
                            name_chapters
                                .get(&normalize_character_name(&node.identity.name))
                                .map_or(0, HashSet::len),
                        ),
                        node.order,
                        normalize_character_name(&node.identity.name),
                    )
                })
                .unwrap()
        };
        let name = preferred.identity.name.clone();
        let name_key = normalize_character_name(&name);
        let mut aliases = BTreeMap::new();
        for index in members {
            let node = &nodes[*index];
            for value in std::iter::once(&node.identity.name)
                .chain(node.identity.aliases.iter())
                .chain(node.aliases.iter())
            {
                let key = normalize_character_name(value);
                if !key.is_empty() && key != name_key {
                    aliases
                        .entry(key)
                        .or_insert_with(|| value.trim().to_owned());
                }
            }
        }
        let aliases = aliases.into_values().collect::<Vec<_>>();
        let order = members
            .iter()
            .map(|index| &nodes[*index])
            .filter(|node| node.id.is_none())
            .map(|node| node.order)
            .min()
            .unwrap_or_else(|| {
                members
                    .iter()
                    .map(|index| nodes[*index].order)
                    .min()
                    .unwrap()
            });
        let description = if keeper.is_some_and(|node| node.user_edited) {
            keeper.unwrap().description.clone()
        } else {
            members
                .iter()
                .map(|index| &nodes[*index])
                .filter(|node| node.id.is_none() && !node.description.trim().is_empty())
                .min_by_key(|node| node.order)
                .or_else(|| {
                    members
                        .iter()
                        .map(|index| &nodes[*index])
                        .filter(|node| !node.description.trim().is_empty())
                        .min_by_key(|node| node.order)
                })
                .map(|node| node.description.clone())
                .unwrap_or_default()
        };
        if keeper.is_none() {
            connection.execute("INSERT INTO illustration_characters(id,project_id,name,name_key,aliases_json,description,first_chapter_order) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                params![id.to_string(),project.to_string(),name,name_key,encode(&aliases)?,description,order])?;
        }
        for index in existing.iter().skip(1) {
            merge_character_identity(connection, project, id, nodes[*index].id.unwrap())?;
        }
        if let Some(keeper) = keeper {
            let stored_aliases: String = connection.query_row(
                "SELECT aliases_json FROM illustration_characters WHERE id=?1",
                [id.to_string()],
                |row| row.get(0),
            )?;
            if keeper.raw_name != name
                || decode::<Vec<String>>(&stored_aliases)? != aliases
                || keeper.description != description
                || keeper.order != order
                || existing.len() > 1
            {
                connection.execute("UPDATE illustration_characters SET name=?1,name_key=?2,aliases_json=?3,description=?4,first_chapter_order=?5,revision=revision+1 WHERE id=?6 AND project_id=?7",
                    params![name,name_key,encode(&aliases)?,description,order,id.to_string(),project.to_string()])?;
            }
        }
        for index in members {
            identities.insert(normalize_character_name(&nodes[*index].raw_name), id);
            identities.insert(normalize_character_name(&nodes[*index].identity.name), id);
        }
        identities.insert(name_key, id);
    }
    Ok(identities)
}

fn apply_manual_identity_edges(
    connection: &Connection,
    project: EntityId,
    nodes: &[IdentityNode],
    parents: &mut [usize],
) -> Result<HashSet<EntityId>, StorageError> {
    let mut targets = HashSet::new();
    // The schema26 migration precedes creation of the manual-evidence table.
    let exists: bool = connection.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='illustration_character_manual_merges')", [], |row| row.get(0))?;
    if !exists {
        return Ok(targets);
    }
    let mut statement = connection.prepare("SELECT target_character_id,source_names_json FROM illustration_character_manual_merges WHERE project_id=?1")?;
    let edges = statement
        .query_map([project.to_string()], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (target, names) in edges {
        let target = canonical_character_id(connection, project, parse_id(&target)?)?;
        let Some(target_index) = nodes.iter().position(|node| node.id == Some(target)) else {
            continue;
        };
        targets.insert(target);
        let names = decode::<Vec<String>>(&names)?
            .into_iter()
            .map(|name| normalize_character_name(&name))
            .collect::<HashSet<_>>();
        for (index, node) in nodes.iter().enumerate() {
            if names.contains(&normalize_character_name(&node.identity.name)) {
                let source_root = root(parents, index);
                let target_root = root(parents, target_index);
                parents[source_root] = target_root;
            }
        }
    }
    Ok(targets)
}

pub(crate) fn reconcile_all_character_identities(
    connection: &Connection,
) -> Result<(), StorageError> {
    let projects = {
        let mut statement = connection.prepare(
            "SELECT DISTINCT project_id FROM illustration_characters ORDER BY project_id",
        )?;
        statement
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?
    };
    for project in projects {
        reconcile_character_identities(connection, parse_id(&project)?, &[])?;
    }
    connection.execute("DELETE FROM illustration_character_index_cache", [])?;
    Ok(())
}

/// Early schema26 builds merged while migration foreign keys were disabled.
/// Repair only absent source identities with a same-project, live redirect.
/// Unrelated legacy FK failures must remain visible instead of being guessed.
pub(crate) fn repair_redirected_character_occurrences(
    connection: &Connection,
) -> Result<(), StorageError> {
    connection.execute_batch(
        "INSERT OR IGNORE INTO illustration_character_occurrences
            (project_id,character_id,chapter_id,summary_revision_id,chapter_order,description)
         SELECT o.project_id,r.canonical_character_id,o.chapter_id,o.summary_revision_id,o.chapter_order,o.description
         FROM illustration_character_occurrences o
         JOIN illustration_character_redirects r ON r.project_id=o.project_id AND r.source_character_id=o.character_id
         JOIN illustration_characters c ON c.project_id=r.project_id AND c.id=r.canonical_character_id
         WHERE NOT EXISTS(SELECT 1 FROM illustration_characters old WHERE old.id=o.character_id);
         DELETE FROM illustration_character_occurrences AS o
         WHERE NOT EXISTS(SELECT 1 FROM illustration_characters old WHERE old.id=o.character_id)
           AND EXISTS(SELECT 1 FROM illustration_character_redirects r
               JOIN illustration_characters c ON c.project_id=r.project_id AND c.id=r.canonical_character_id
               WHERE r.project_id=o.project_id AND r.source_character_id=o.character_id);",
    )?;
    Ok(())
}

pub(super) fn canonical_character_id(
    connection: &Connection,
    project: EntityId,
    id: EntityId,
) -> Result<EntityId, StorageError> {
    let found: Option<String> = connection.query_row(
        "SELECT id FROM illustration_characters WHERE project_id=?1 AND id=?2
         UNION ALL SELECT canonical_character_id FROM illustration_character_redirects WHERE project_id=?1 AND source_character_id=?2 LIMIT 1",
        params![project.to_string(),id.to_string()],|row|row.get(0)).optional()?;
    found
        .map(|value| parse_id(&value))
        .transpose()?
        .ok_or_else(|| missing("character", id))
}

pub(super) fn canonical_asset_target(
    connection: &Connection,
    request: &ImageAssetRequest,
) -> Result<Option<String>, StorageError> {
    if request.purpose != "character" {
        return Ok(request.target_id.clone());
    }
    let id = request
        .target_id
        .as_deref()
        .ok_or_else(|| invalid("Character portrait target is required"))?;
    Ok(Some(
        canonical_character_id(connection, request.project_id, parse_id(id)?)?.to_string(),
    ))
}

/// Caller owns the immediate transaction. Only current asset ownership and scene
/// drafts change. Job/draft/reference input JSON and image bytes remain untouched.
pub(super) fn merge_character_identity(
    connection: &Connection,
    project: EntityId,
    destination: EntityId,
    source: EntityId,
) -> Result<(), StorageError> {
    if source == destination {
        return Err(invalid("cannot merge a character into itself"));
    }
    let (name,aliases,description):(String,String,String)=connection.query_row(
        "SELECT name,aliases_json,description FROM illustration_characters WHERE project_id=?1 AND id=?2",
        params![project.to_string(),source.to_string()],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?)))?;
    canonical_character_id(connection, project, destination)?;
    connection.execute("UPDATE illustration_character_redirects SET canonical_character_id=?1 WHERE project_id=?2 AND canonical_character_id=?3",params![destination.to_string(),project.to_string(),source.to_string()])?;
    connection.execute("INSERT INTO illustration_character_redirects(project_id,source_character_id,canonical_character_id,source_name,source_aliases_json,source_description,merged_at) VALUES(?1,?2,?3,?4,?5,?6,?7)",params![project.to_string(),source.to_string(),destination.to_string(),name,aliases,description,now()])?;
    connection.execute("INSERT OR IGNORE INTO illustration_primary_portraits(project_id,character_id,asset_id) SELECT project_id,?1,asset_id FROM illustration_primary_portraits WHERE character_id=?2",params![destination.to_string(),source.to_string()])?;
    connection.execute(
        "DELETE FROM illustration_primary_portraits WHERE character_id=?1",
        [source.to_string()],
    )?;
    connection.execute("INSERT OR IGNORE INTO illustration_character_occurrences(project_id,character_id,chapter_id,summary_revision_id,chapter_order,description) SELECT project_id,?1,chapter_id,summary_revision_id,chapter_order,description FROM illustration_character_occurrences WHERE character_id=?2",params![destination.to_string(),source.to_string()])?;
    // Migrations run with FK enforcement paused, so do not depend on CASCADE.
    connection.execute(
        "DELETE FROM illustration_character_occurrences WHERE project_id=?1 AND character_id=?2",
        params![project.to_string(), source.to_string()],
    )?;
    let assets = {
        let mut statement=connection.prepare("SELECT id,payload_json FROM image_assets WHERE project_id=?1 AND purpose='character' AND target_id=?2")?;
        statement
            .query_map(params![project.to_string(), source.to_string()], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?
    };
    for (asset_id, payload) in assets {
        let mut asset: ImageAsset = decode(&payload)?;
        asset.target_id = Some(destination.to_string());
        connection.execute(
            "UPDATE image_assets SET target_id=?1,payload_json=?2 WHERE id=?3",
            params![destination.to_string(), encode(&asset)?, asset_id],
        )?;
    }
    let drafts = {
        let mut statement = connection.prepare(
            "SELECT scene_id,payload_json FROM illustration_scene_drafts WHERE project_id=?1",
        )?;
        statement
            .query_map([project.to_string()], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?
    };
    for (scene_id, payload) in drafts {
        let mut draft: IllustrationSceneDraft = decode(&payload)?;
        if !draft.character_ids.contains(&source) {
            continue;
        }
        for id in &mut draft.character_ids {
            if *id == source {
                *id = destination;
            }
        }
        let old_count = draft.character_ids.len();
        let mut seen = HashSet::new();
        draft.character_ids.retain(|id| seen.insert(*id));
        if draft.character_ids.len() != old_count {
            draft.characters_confirmed = false;
        }
        draft.revision += 1;
        connection.execute("UPDATE illustration_scene_drafts SET revision=?1,payload_json=?2 WHERE project_id=?3 AND scene_id=?4",params![draft.revision,encode(&draft)?,project.to_string(),scene_id])?;
        connection.execute(
            "DELETE FROM illustration_scene_characters WHERE project_id=?1 AND scene_id=?2",
            params![project.to_string(), scene_id],
        )?;
        for (ordinal, id) in draft.character_ids.iter().enumerate() {
            connection.execute(
                "INSERT INTO illustration_scene_characters VALUES(?1,?2,?3,?4)",
                params![
                    project.to_string(),
                    scene_id,
                    ordinal as i64,
                    id.to_string()
                ],
            )?;
        }
    }
    connection.execute(
        "DELETE FROM illustration_characters WHERE project_id=?1 AND id=?2",
        params![project.to_string(), source.to_string()],
    )?;
    Ok(())
}
