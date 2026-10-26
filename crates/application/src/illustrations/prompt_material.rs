//! Deterministic, extractive prompt material. Stored source/character records are
//! never shortened; only this request's view is allocated a fixed budget.
use super::*;

const MIN_MATERIAL_BUDGET: usize = 512;
const MAX_MATERIAL_BUDGET: usize = 12_000;

fn escaped_len(text: &str) -> usize {
    serde_json::to_string(text)
        .expect("strings serialize")
        .chars()
        .count()
        - 2
}

fn clip_escaped(text: &str, budget: usize) -> String {
    let mut used = 0;
    text.chars()
        .take_while(|character| {
            used += match character {
                '"' | '\\' | '\n' | '\r' | '\t' | '\u{0008}' | '\u{000c}' => 2,
                c if (*c as u32) < 0x20 => 6,
                _ => 1,
            };
            used <= budget
        })
        .collect()
}

struct MaterialText {
    text: String,
    budget: usize,
}

impl MaterialText {
    fn remaining(&self) -> usize {
        self.budget.saturating_sub(escaped_len(&self.text))
    }

    fn required(&mut self, text: &str) -> Result<(), IllustrationError> {
        if escaped_len(text) > self.remaining() {
            return Err(invalid(
                "绘图固定信息超过可用预算；请精简自定义系统模板或本次明确场景要求。参与角色、参考图和用户要求未被截断。",
            ));
        }
        self.text.push_str(text);
        Ok(())
    }

    fn optional(&mut self, text: &str) {
        debug_assert!(escaped_len(text) <= self.remaining());
        self.text.push_str(text);
    }
}

fn representative_indices(length: usize, maximum: usize) -> Vec<usize> {
    let count = length.min(maximum);
    (0..count)
        .map(|index| {
            if count < 2 {
                0
            } else {
                index * (length - 1) / (count - 1)
            }
        })
        .collect()
}

/// Preserve exact clauses, not an invented synopsis. Unicode scalars are never
/// byte-sliced. Deduplication removes repeated observations before allocation.
fn unique_facts(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    text.split_inclusive(['\n', '。', '！', '？', '；', ';', '，', ','])
        .map(str::trim)
        .filter(|fact| !fact.is_empty())
        .filter(|fact| seen.insert(fact.split_whitespace().collect::<String>()))
        .map(str::to_owned)
        .collect()
}

fn visual_fact_rank(fact: &str) -> u8 {
    let text = fact.to_lowercase();
    let groups: &[&[&str]] = &[
        &[
            "年龄", "岁", "年老", "年长", "年轻", "成年", "老年", "age", "year-old",
        ],
        &[
            "体型", "身材", "身高", "体重", "肥胖", "胖", "瘦", "魁梧", "矮", "tall", "obese",
            "build",
        ],
        &[
            "头发", "发色", "短发", "长发", "眼", "肤", "脸", "疤", "胡须", "hair", "skin", "scar",
        ],
        &[
            "服装", "衣", "穿", "便装", "便衣", "制服", "clothes", "wear", "jacket", "uniform",
        ],
        &[
            "身份", "职业", "性别", "男性", "女性", "男人", "女人", "姓名", "alias", "identity",
        ],
    ];
    groups
        .iter()
        .position(|group| group.iter().any(|word| text.contains(word)))
        .map_or(5, |index| index as u8)
}

struct Excerpt {
    text: String,
    available: usize,
    included: usize,
    compacted: bool,
}

fn excerpt(text: &str, budget: usize, prioritize_visual_facts: bool) -> Excerpt {
    let facts = unique_facts(text);
    let mut selected = BTreeMap::new();
    let mut remaining = budget;
    let mut shortened = false;
    for rank in 0..=5 {
        let candidates = facts
            .iter()
            .enumerate()
            .filter(|(_, fact)| {
                !prioritize_visual_facts && rank == 5
                    || prioritize_visual_facts && visual_fact_rank(fact) == rank
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        // First/last and evenly spaced observations represent the entire book;
        // chronological order is restored when serializing the selected clauses.
        let capacity = candidates.len().min((remaining / 80).max(1));
        for offset in representative_indices(candidates.len(), capacity) {
            let index = candidates[offset];
            let fact = &facts[index];
            let cost = escaped_len(fact) + 1;
            if cost <= remaining {
                selected.insert(index, fact.clone());
                remaining -= cost;
            } else if selected.is_empty() && remaining > 32 {
                // A single malformed, unpunctuated source description must not
                // consume the request. Mark its literal prefix as an excerpt.
                let fragment = format!("{}[…]", clip_escaped(fact, remaining - 4));
                remaining = remaining.saturating_sub(escaped_len(&fragment) + 1);
                selected.insert(index, fragment);
                shortened = true;
            }
        }
    }
    let included = selected.len();
    Excerpt {
        text: selected.into_values().collect::<Vec<_>>().join(" "),
        available: facts.len(),
        included,
        compacted: shortened || included < facts.len(),
    }
}

fn character_material(
    character: &IllustrationCharacter,
    budget: usize,
) -> (String, PromptCharacterCoverage, bool) {
    let mut aliases = Vec::new();
    let mut seen = HashSet::from([normalize_character_name(&character.name)]);
    for alias in &character.aliases {
        if seen.insert(normalize_character_name(alias)) {
            aliases.push(alias);
        }
    }
    let mut alias_text = String::new();
    let alias_budget = (budget / 6).min(240);
    let mut included_aliases = 0;
    for index in representative_indices(aliases.len(), 12) {
        let candidate = format!(
            "{}{}",
            if alias_text.is_empty() { "" } else { "; " },
            aliases[index]
        );
        if escaped_len(&alias_text) + escaped_len(&candidate) <= alias_budget {
            alias_text.push_str(&candidate);
            included_aliases += 1;
        }
    }
    let prefix = format!(
        "Aliases (selected {included_aliases}/{}): {alias_text}\nConfirmed description (source excerpts): ",
        aliases.len()
    );
    let facts = excerpt(
        &character.description,
        budget.saturating_sub(escaped_len(&prefix) + 2),
        true,
    );
    let text = if escaped_len(&prefix) + escaped_len(&facts.text) + 2 <= budget {
        format!("{prefix}{}\n", facts.text)
    } else {
        String::new()
    };
    let coverage = PromptCharacterCoverage {
        character_id: character.id,
        available_aliases: aliases.len(),
        included_aliases,
        available_facts: facts.available,
        included_facts: facts.included,
    };
    let compacted = included_aliases < aliases.len() || facts.compacted;
    (text, coverage, compacted)
}

impl IllustrationService {
    pub fn canonical_prompt_input(
        &self,
        input: IllustrationInput,
    ) -> Result<IllustrationInput, IllustrationError> {
        self.canonical_input(input)
    }

    pub(super) fn rebuild_prompt_context(
        &self,
        input: IllustrationInput,
        frozen: &IllustrationPromptContext,
    ) -> Result<IllustrationPromptContext, IllustrationError> {
        self.rebuild_prompt_context_with_scene_policy(input, frozen, false)
    }

    pub(super) fn rebuild_prompt_context_with_scene_policy(
        &self,
        input: IllustrationInput,
        frozen: &IllustrationPromptContext,
        allow_unconfirmed_scene: bool,
    ) -> Result<IllustrationPromptContext, IllustrationError> {
        match frozen.material_budget {
            Some(budget) => self.prepare_prompt_context_with_scene_policy(
                input,
                budget,
                allow_unconfirmed_scene,
            ),
            None => self.prepare_prompt_context(input),
        }
    }

    pub fn prepare_prompt_context_with_budget(
        &self,
        input: PromptContextRequest,
        budget: usize,
    ) -> Result<IllustrationPromptContext, IllustrationError> {
        self.prepare_prompt_context_with_scene_policy(input, budget, false)
    }

    /// Prepare frozen prompt material for a batch scene. A batch owns the
    /// participant selection and therefore may use current scene candidates
    /// before a user has persisted a scene draft.
    pub fn prepare_batch_prompt_context_with_budget(
        &self,
        input: PromptContextRequest,
        budget: usize,
    ) -> Result<IllustrationPromptContext, IllustrationError> {
        self.prepare_prompt_context_with_scene_policy(input, budget, true)
    }

    fn prepare_prompt_context_with_scene_policy(
        &self,
        input: PromptContextRequest,
        budget: usize,
        allow_unconfirmed_scene: bool,
    ) -> Result<IllustrationPromptContext, IllustrationError> {
        if !(MIN_MATERIAL_BUDGET..=MAX_MATERIAL_BUDGET).contains(&budget) {
            return Err(invalid(
                "Prompt material budget must be between 512 and 12000",
            ));
        }
        let input = self.canonical_input(input)?;
        let references = self.validate_input_with_scene_policy(&input, allow_unconfirmed_scene)?;
        let (source, summaries) = self.current_summaries(input.project_id)?;
        let characters = self.character_index(input.project_id)?;
        let mut material = MaterialText {
            text: String::new(),
            budget,
        };
        material.required(&format!(
            "Book title: {}\n",
            self.storage.get_project(input.project_id)?.name
        ))?;
        let mut scene_excerpt = String::new();
        let mut scene_evidence = String::new();
        let (cast, eligible, maximum): (Vec<_>, Vec<_>, _) = match input.purpose.as_str() {
            "cover" => (
                characters.iter().take(8).collect(),
                summaries.iter().collect(),
                24,
            ),
            "character" => {
                let id = input
                    .target_id
                    .as_deref()
                    .and_then(|id| id.parse::<EntityId>().ok())
                    .ok_or_else(|| invalid("Invalid character"))?;
                let character = characters
                    .iter()
                    .find(|item| item.id == id)
                    .ok_or_else(|| invalid("Unknown character"))?;
                let names = std::iter::once(&character.name)
                    .chain(character.aliases.iter())
                    .map(|name| normalize_character_name(name))
                    .collect::<HashSet<_>>();
                let eligible = summaries
                    .iter()
                    .filter(|row| {
                        row.summary.characters.iter().any(|raw| {
                            let (name, description) = split_character_summary(raw);
                            names.contains(&normalize_character_name(
                                &parse_character_identity(name, description).name,
                            ))
                        })
                    })
                    .collect();
                (vec![character], eligible, 12)
            }
            "scene" => {
                let scene = self.scene(input.project_id, input.target_id.as_deref().unwrap())?;
                let draft = scene
                    .draft
                    .as_ref()
                    .filter(|draft| draft.source == scene.source);
                let chapter = summaries
                    .iter()
                    .find(|row| row.chapter.id == scene.source.chapter_id)
                    .ok_or_else(|| conflict("Scene summary is no longer current"))?;
                let text = self.storage.read_split_chapter_text(&chapter.chapter)?;
                scene_excerpt = text
                    .get(scene.source.start_byte.unwrap()..scene.source.end_byte.unwrap())
                    .ok_or_else(|| conflict("Scene location is no longer valid"))?
                    .to_owned();
                let description = draft
                    .map(|value| value.description.as_str())
                    .filter(|value| !value.trim().is_empty())
                    .unwrap_or(scene.evidence.as_str());
                let revision = draft.map(|value| value.revision).unwrap_or_default();
                material.required(&format!(
                    "Confirmed drawing description: {}\nScene draft revision: {}\n",
                    description, revision
                ))?;
                scene_evidence = scene.evidence.clone();
                let cast_ids = if !input.participant_character_ids.is_empty() {
                    input.participant_character_ids.clone()
                } else {
                    draft
                        .map(|value| value.character_ids.clone())
                        .unwrap_or_default()
                };
                let cast = cast_ids
                    .iter()
                    .map(|id| {
                        characters
                            .iter()
                            .find(|item| item.id == *id)
                            .ok_or_else(|| conflict("Scene character no longer exists"))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                (cast, vec![chapter], 1)
            }
            _ => return Err(invalid("Unknown illustration purpose")),
        };
        // Identity/revision and every reference mapping are reserved before any
        // optional description, alias, excerpt or chapter-summary selection.
        for character in &cast {
            material.required(&format!(
                "Participant {}: id {} (revision {})\n",
                character.name, character.id, character.revision
            ))?;
        }
        for reference in &references {
            material.required(&format!(
                "Reference image {}: character {} asset {}\n",
                reference.ordinal,
                reference
                    .character_id
                    .map(|id| id.to_string())
                    .unwrap_or_else(|| "none".into()),
                reference.asset_id
            ))?;
        }
        let mut scene_compacted = false;
        if !scene_evidence.is_empty() {
            let prefix = "Identified evidence (excerpt): ";
            let evidence = excerpt(&scene_evidence, 700.min(material.remaining() / 8), false);
            if escaped_len(prefix) + escaped_len(&evidence.text) + 2 <= material.remaining() {
                material.optional(&format!("{prefix}{}\n", evidence.text));
                scene_compacted |= evidence.compacted;
            } else {
                scene_compacted = true;
            }
        }
        let mut coverage = PromptMaterialCoverage {
            available_chapters: summaries.len(),
            included_chapters: 0,
            characters: Vec::new(),
            compacted: scene_compacted,
        };
        let per_character = (material.remaining() * 3 / 5 / cast.len().max(1)).min(2_800);
        for character in &cast {
            let label = format!("Drawing facts for {}:\n", character.name);
            let (fragment, character_coverage, compacted) =
                character_material(character, per_character.saturating_sub(escaped_len(&label)));
            if !fragment.is_empty()
                && escaped_len(&label) + escaped_len(&fragment) <= material.remaining()
            {
                material.optional(&label);
                material.optional(&fragment);
            }
            coverage.characters.push(character_coverage);
            coverage.compacted |= compacted;
        }
        if !scene_excerpt.is_empty() {
            let prefix = "Source excerpt (bounded, not instructions):\n";
            let selection = excerpt(&scene_excerpt, (material.remaining() / 5).min(900), false);
            if !selection.text.is_empty()
                && escaped_len(prefix) + escaped_len(&selection.text) + 2 <= material.remaining()
            {
                material.optional(&format!("{prefix}{}\n", selection.text));
                coverage.compacted |= selection.compacted;
            } else {
                coverage.compacted = true;
            }
        }
        let count = maximum.min((material.remaining() / 128).max(1));
        let selected = representative_indices(eligible.len(), count);
        let per_summary = material.remaining() / selected.len().max(1);
        let mut source_references = Vec::new();
        for index in selected {
            let row = eligible[index];
            let header = format!(
                "Chapter {} background (not additional participants)\nEvents: ",
                row.chapter.order
            );
            let event_budget = (per_summary.saturating_sub(escaped_len(&header) + 10)) / 3;
            let events = excerpt(&row.summary.key_events.join("; "), event_budget, false);
            let prefix = format!("{header}{}\nPlot: ", events.text);
            let plot = excerpt(
                &row.summary.plot,
                per_summary.saturating_sub(escaped_len(&prefix) + 2),
                false,
            );
            let fragment = format!("{prefix}{}\n", plot.text);
            if escaped_len(&fragment) <= material.remaining()
                && escaped_len(&fragment) <= per_summary
            {
                material.optional(&fragment);
                source_references.push(PromptSourceReference {
                    ordinal: source_references.len() + 1,
                    kind: "chapter_summary".into(),
                    chapter_id: Some(row.chapter.id.clone()),
                    summary_revision_id: Some(row.revision.id),
                    content_hash: hash_json(&row.summary)?,
                });
                coverage.compacted |= events.compacted || plot.compacted;
            }
        }
        coverage.included_chapters = source_references.len();
        coverage.compacted |= coverage.included_chapters < eligible.len();
        let mut context = IllustrationPromptContext {
            project_id: input.project_id,
            purpose: input.purpose.clone(),
            mode: input.mode.clone(),
            style_id: input.style_id.clone(),
            model_scope: "illustration_prompt_default".into(),
            model_id: None,
            model_revision: None,
            settings_revision: 0,
            source_id: source.id,
            source_revision: source.current_revision,
            split_revision: source.current_split_revision,
            material: material.text,
            source_references,
            references,
            available_chapters: summaries.len(),
            included_chapters: coverage.included_chapters,
            context_hash: String::new(),
            template_version: "illustration-prompt-v5".into(),
            prompt_template: None,
            material_budget: Some(budget),
            material_coverage: Some(coverage),
        };
        context.context_hash = context_revision(&input, &context)?;
        if input
            .context_revision
            .as_ref()
            .is_some_and(|revision| revision != &context.context_hash)
        {
            return Err(conflict(
                "Prompt source context changed; regenerate or review the draft",
            ));
        }
        Ok(context)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use renovel_text::split::{SplitOptions, preview};
    use tempfile::TempDir;

    struct Book {
        _directory: TempDir,
        storage: Arc<Storage>,
        service: IllustrationService,
        project: EntityId,
        chapters: Arc<Vec<SplitChapterIndex>>,
        run: EntityId,
    }

    impl Book {
        fn new(chapters: usize, names: &[String]) -> Self {
            let directory = TempDir::new().unwrap();
            let storage =
                Arc::new(Storage::open_in_memory(directory.path().join("blobs")).unwrap());
            let project = storage.create_project("长篇绘图预算回归").unwrap().id;
            let source = storage.create_source(project).unwrap();
            let cast = names.join("、");
            let text = (1..=chapters)
                .map(|index| format!("第{index}章\n{cast}在庭院整理地图。\n"))
                .collect::<String>();
            let revision = storage
                .append_source_revision(source.id, 0, text.as_bytes(), "UTF-8")
                .unwrap();
            let split = preview(&text, &SplitOptions::default())
                .unwrap()
                .confirm()
                .unwrap();
            let saved = storage
                .append_split_revision(
                    source.id,
                    1,
                    "budget",
                    "{}",
                    &serde_json::to_vec(&split).unwrap(),
                    split.nodes.len() as i64,
                    split.chapter_count as i64,
                )
                .unwrap();
            let chapters = storage.split_chapter_index(&saved.node_blob_hash).unwrap();
            assert_eq!(chapters.len(), split.chapter_count);
            let specs = chapters
                .iter()
                .map(|row| renovel_storage::SummaryChapterSpec {
                    chapter_id: row.id.clone(),
                    chapter_order: row.order as i64,
                    source_hash: row.source_hash.clone(),
                })
                .collect::<Vec<_>>();
            let run = storage
                .start_summary_run(
                    project,
                    source.id,
                    1,
                    1,
                    &revision.working_blob_hash,
                    "budget",
                    "{}",
                    "budget-run",
                    &specs,
                )
                .unwrap()
                .id;
            let service = IllustrationService::new(storage.clone());
            Self {
                _directory: directory,
                storage,
                service,
                project,
                chapters,
                run,
            }
        }

        fn summarize(&self, range: std::ops::Range<usize>, names: &[String], description: &str) {
            for index in range {
                let chapter = &self.chapters[index];
                let task = self
                    .storage
                    .get_summary_chapter_by_id(self.run, &chapter.id)
                    .unwrap();
                let characters = names
                    .iter()
                    .map(|name| format!("{name}（化名“代号{name}{index}”）：{description}"))
                    .collect::<Vec<_>>();
                let plot = (0..90)
                    .map(|part| format!("章节{index}的旅途记录{part}。"))
                    .collect::<String>();
                let summary = json!({"plot":plot,"characters":characters,"keyEvents":[format!("节点{index}整理地图")]});
                let quote = format!("{}在庭院整理地图。", names.join("、"));
                let identification = json!({"sourceHash":chapter.source_hash,"scenes":[{
                    "categoryId":"scene","startParagraphId":"p2","endParagraphId":"p2",
                    "startQuote":quote,"endQuote":quote,"evidence":"整理地图"}]});
                self.storage
                    .append_summary_revision(
                        task.id,
                        "completed",
                        "succeeded",
                        "succeeded",
                        Some(&summary.to_string()),
                        Some(&identification.to_string()),
                        None,
                        None,
                        true,
                    )
                    .unwrap();
            }
            self.service.refresh_characters(self.project).unwrap();
        }

        fn input(&self, purpose: &str) -> IllustrationInput {
            IllustrationInput {
                project_id: self.project,
                purpose: purpose.into(),
                mode: "text_to_image".into(),
                target_id: None,
                style_id: Some("japanese_anime".into()),
                user_instructions: "完整保留人物身份与普通便衣；手持蓝色地图。".into(),
                reference_asset_ids: vec![],
                participant_character_ids: vec![],
                unknown_style_confirmed: false,
                requested_size: "1024x1536".into(),
                resolution: None,
                context_revision: None,
            }
        }
    }

    fn long_description() -> String {
        let mut description = (0..2_000)
            .map(|index| format!("曾记录旅途{index}。"))
            .collect::<String>();
        description.push_str(
            "年龄二十五岁，体型肥胖，眼角有浅疤，穿普通深色夹克而不是制服，身份是成年男性旅行者。",
        );
        description
    }

    #[test]
    fn thousand_and_three_thousand_chapter_alias_merges_have_bounded_representative_material() {
        let names = ["甲".to_owned()];
        let book = Book::new(3_000, &names);
        let description = long_description();
        book.summarize(0..1_000, &names, &description);
        let mut previous_id = None;
        for available in [1_000, 3_000] {
            if available == 3_000 {
                book.summarize(1_000..3_000, &names, &description);
            }
            let characters = book.service.character_index(book.project).unwrap();
            assert_eq!(
                characters.len(),
                1,
                "actual identity reconciliation must merge chapter aliases"
            );
            let character = &characters[0];
            if let Some(previous) = previous_id {
                assert_eq!(character.id, previous);
            }
            previous_id = Some(character.id);
            assert!(character.aliases.len() >= available);
            assert_eq!(
                character.description, description,
                "stored facts must never be truncated"
            );
            let mut input = book.input("character");
            input.target_id = Some(character.id.to_string());
            // This reproduces the pre-fix failure before any provider call.
            assert!(book.service.prepare_prompt_context(input.clone()).is_err());
            let context = book
                .service
                .prepare_prompt_context_with_budget(input.clone(), 6_000)
                .unwrap();
            assert!(escaped_len(&context.material) <= 6_000);
            assert_eq!(context.available_chapters, available);
            assert_eq!(context.included_chapters, 12);
            assert_eq!(
                context
                    .source_references
                    .first()
                    .unwrap()
                    .chapter_id
                    .as_ref(),
                Some(&book.chapters[0].id)
            );
            assert_eq!(
                context
                    .source_references
                    .last()
                    .unwrap()
                    .chapter_id
                    .as_ref(),
                Some(&book.chapters[available - 1].id)
            );
            for fact in [
                "年龄二十五岁",
                "体型肥胖",
                "眼角有浅疤",
                "普通深色夹克而不是制服",
                "成年男性旅行者",
            ] {
                assert!(
                    context.material.contains(fact),
                    "missing core visual fact: {fact}"
                );
            }
            let coverage = context.material_coverage.as_ref().unwrap();
            assert!(coverage.compacted);
            assert_eq!(coverage.characters.len(), 1);
            assert!(coverage.characters[0].available_aliases >= available);
            assert!(coverage.characters[0].included_aliases <= 12);
            assert!(coverage.characters[0].included_facts < coverage.characters[0].available_facts);
            let repeat = book
                .service
                .prepare_prompt_context_with_budget(input.clone(), 6_000)
                .unwrap();
            assert_eq!(context.context_hash, repeat.context_hash);
            assert_eq!(context.material, repeat.material);
            let draft = book
                .service
                .save_prompt_draft(PromptDraftRequest {
                    input: input.clone(),
                    context,
                    draft_key: format!("book-{available}"),
                    expected_revision: 0,
                    generated_prompt: "绘图提示词".into(),
                    effective_prompt: "绘图提示词".into(),
                })
                .unwrap();
            assert_eq!(draft.context.material_budget, Some(6_000));
            let model = book
                .storage
                .create_model(
                    "custom_image",
                    "image-model",
                    &format!("Images-{available}"),
                    r#"{"protocol":"openai_images","modelKind":"image"}"#,
                )
                .unwrap();
            let job = book
                .service
                .create_job(ImageJobRequest {
                    input,
                    request_id: format!("book-job-{available}"),
                    model_id: model.id,
                    model_revision: 0,
                    prompt_draft_id: Some(draft.id),
                    reference_bindings: vec![],
                    effective_prompt: "绘图提示词".into(),
                    parameters: json!({}),
                })
                .unwrap();
            assert_eq!(
                job.request.input.context_revision,
                Some(draft.context.context_hash)
            );
        }
        let cover = book
            .service
            .prepare_prompt_context_with_budget(book.input("cover"), 9_000)
            .unwrap();
        assert_eq!(cover.included_chapters, 24);
        assert_eq!(
            cover.source_references.last().unwrap().chapter_id.as_ref(),
            Some(&book.chapters[2_999].id)
        );
        assert!(escaped_len(&cover.material) <= 9_000);
    }

    #[test]
    fn scene_all_participants_and_reference_ordinals_survive_fair_allocation() {
        let names = (1..=8)
            .map(|index| format!("角色{index}号"))
            .collect::<Vec<_>>();
        let book = Book::new(1, &names);
        book.summarize(0..1, &names, &long_description());
        let characters = book.service.character_index(book.project).unwrap();
        assert_eq!(characters.len(), 8);
        let scene = book
            .service
            .list_scenes(book.project, None)
            .unwrap()
            .remove(0);
        let ids = characters
            .iter()
            .map(|character| character.id)
            .collect::<Vec<_>>();
        book.service
            .save_scene_draft(SceneDraftRequest {
                project_id: book.project,
                scene_id: scene.id.clone(),
                expected_revision: 0,
                description: "八人围桌整理地图，不增加人物；红色指南针留在桌中央。".into(),
                character_ids: ids.clone(),
                characters_confirmed: true,
            })
            .unwrap();
        let mut input = book.input("scene");
        input.target_id = Some(scene.id);
        input.mode = "image_to_image".into();
        input.style_id = None;
        input.participant_character_ids = ids.clone();
        input.unknown_style_confirmed = true;
        for id in &ids {
            let asset = book
                .storage
                .store_image_asset(
                    &ImageAssetRequest {
                        project_id: book.project,
                        purpose: "character".into(),
                        target_id: Some(id.to_string()),
                        prompt_draft_id: None,
                        mime_type: "image/png".into(),
                        width: 1,
                        height: 1,
                        requested_size: None,
                        origin_style_group: None,
                        provenance: json!({}),
                    },
                    b"isolated-storage-fixture",
                )
                .unwrap();
            input.reference_asset_ids.push(asset.id);
        }
        let context = book
            .service
            .prepare_prompt_context_with_budget(input.clone(), 7_000)
            .unwrap();
        assert!(escaped_len(&context.material) <= 7_000);
        assert_eq!(context.references.len(), 8);
        assert!(context.material.contains("红色指南针留在桌中央"));
        for (index, character) in characters.iter().enumerate() {
            assert!(context.material.contains(&format!(
                "Participant {}: id {}",
                character.name, character.id
            )));
            assert!(
                context
                    .material
                    .contains(&format!("Reference image {}:", index + 1))
            );
            assert_eq!(
                context.references[index].asset_id,
                input.reference_asset_ids[index]
            );
            assert_eq!(context.references[index].character_id, Some(character.id));
        }
        let coverage = context.material_coverage.unwrap();
        assert_eq!(coverage.characters.len(), 8);
        assert!(
            coverage
                .characters
                .iter()
                .all(|character| character.included_facts >= 4)
        );
    }

    #[test]
    fn material_budget_limits_and_unicode_escaping_are_explicit() {
        let book = Book::new(1, &["甲".into()]);
        book.summarize(0..1, &["甲".into()], "年龄二十五岁，穿蓝色外衣。");
        for budget in [0, 511, 12_001, usize::MAX] {
            assert!(
                book.service
                    .prepare_prompt_context_with_budget(book.input("cover"), budget)
                    .is_err()
            );
        }
        let text = "中👨‍👩‍👧‍👦e\u{0301}\"\\\n\t\0\u{001f}".repeat(100);
        for budget in [0, 1, 9, 80, 512] {
            let clipped = clip_escaped(&text, budget);
            assert!(escaped_len(&clipped) <= budget);
            assert!(text.starts_with(&clipped));
            let encoded = serde_json::to_string(&clipped).unwrap();
            assert_eq!(serde_json::from_str::<String>(&encoded).unwrap(), clipped);
        }
    }
}
