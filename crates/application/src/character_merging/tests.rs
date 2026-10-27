use super::*;
use renovel_domain::{EntityId, IllustrationCharacter};

fn card(name: &str, description: &str, chapters: usize) -> CharacterMergeCard {
    CharacterMergeCard {
        character: IllustrationCharacter {
            id: EntityId::new_v4(),
            project_id: EntityId::new_v4(),
            name: name.into(),
            aliases: vec![],
            description: description.into(),
            appearance_chapters: chapters,
            summarized_chapters: 100,
            appearance_probability: chapters as f64 / 100.0,
            first_chapter_order: 0,
            revision: 1,
            primary_portrait_asset_id: None,
        },
        evidence: vec![],
    }
}

#[test]
fn appearance_threshold_is_inclusive_exact_and_zero_selects_everyone() {
    let mut cards = vec![
        card("不足", "", 4),
        card("边界", "", 5),
        card("高频", "", 100),
    ];
    cards[0].character.appearance_probability = 0.05; // Display rounding must not admit 4/100.
    assert_eq!(
        select_characters(cards.clone(), 5.0)
            .unwrap()
            .iter()
            .map(|c| c.character.name.as_str())
            .collect::<Vec<_>>(),
        vec!["边界", "高频"]
    );
    assert_eq!(select_characters(cards.clone(), 0.0).unwrap().len(), 3);
    assert_eq!(select_characters(cards.clone(), 100.0).unwrap().len(), 1);
    cards[0].character.summarized_chapters = 1000;
    assert_eq!(select_characters(cards.clone(), 0.4).unwrap().len(), 3);
    for invalid in [-1.0, 100.1, f64::NAN, f64::INFINITY] {
        assert!(select_characters(cards.clone(), invalid).is_err());
    }
}

#[test]
fn complete_requests_are_bounded_and_every_identity_is_covered() {
    let mut cards = (0..85)
        .map(|i| card(&format!("角色{i}"), &"侦探曾在甲城发现线索。".repeat(40), 1))
        .collect::<Vec<_>>();
    cards.push(card(
        "长资料",
        &"𠮷字和\"特殊符号\\以及长段资料。".repeat(3000),
        2,
    ));
    for (model, limit) in [
        ("openai-codex-oauth:gpt-5.6-sol", 10_000),
        ("openai-codex-oauth:gpt-5.6-sol", 50_000),
        ("unknown-provider", 100_000),
    ] {
        let batches = discovery_batches(&cards, model, limit).unwrap();
        let visited = batches
            .iter()
            .flat_map(|b| b.character_indices.clone())
            .collect::<HashSet<_>>();
        assert_eq!(visited.len(), cards.len());
        for batch in batches {
            assert!(
                count_request(&request_for_batch(&cards, &batch, model))
                    <= character_merge_pack_limit(limit)
            );
        }
        let pair = pair_batches(&cards, &[[0, 85]], model, "verify", limit).unwrap();
        assert!(
            count_request(&request_for_batch(&cards, &pair[0], model))
                <= character_merge_pack_limit(limit)
        );
    }
    assert!(cards[85].character.description.len() > 10_000);
}

#[test]
fn larger_budgets_pack_more_characters_and_pairs_without_count_caps() {
    let cards = (0..100)
        .map(|i| {
            card(
                &format!("角色{i}"),
                &"曾在白鹭街经营书店并向侦探提供线索。".repeat(30),
                1,
            )
        })
        .collect::<Vec<_>>();
    let model = "openai-codex-oauth:gpt-5.6-sol";
    let small = discovery_batches(&cards, model, 10_000).unwrap();
    let large = discovery_batches(&cards, model, 50_000).unwrap();
    assert!(large.len() < small.len());
    assert!(
        large
            .iter()
            .any(|b| b.character_indices.len() > 24 && b.input_tokens > 10_000)
    );
    let pairs = (1..100).map(|i| [i, 0]).collect::<Vec<_>>();
    for stage in ["cross", "verify"] {
        let small = pair_batches(&cards, &pairs, model, stage, 10_000).unwrap();
        let large = pair_batches(&cards, &pairs, model, stage, 50_000).unwrap();
        assert!(large.len() < small.len());
        assert!(large.iter().any(|b| b.pairs.len() > 20));
        assert_eq!(
            large
                .iter()
                .flat_map(|b| b.pairs.clone())
                .collect::<Vec<_>>(),
            pairs
        );
        for batch in &large {
            assert!(batch.input_tokens <= 42_500);
            for child in split_batch(batch).unwrap_or_default() {
                assert!(count_request(&request_for_batch(&cards, &child, model)) <= 42_500);
            }
        }
    }
}

#[test]
fn invalid_and_insufficient_budgets_fail_without_modifying_material() {
    assert!(validate_input_token_limit(0).is_err());
    if usize::BITS >= 64 {
        assert!(validate_input_token_limit(9_007_199_254_740_992u64 as usize).is_err());
        assert!(validate_input_token_limit(9_007_199_254_740_991u64 as usize).is_ok());
    }
    let cards = vec![card("甲", "资料", 1), card("乙", "资料", 1)];
    assert!(
        discovery_batches(&cards, "gpt-5", 1)
            .unwrap_err()
            .contains("1 token")
    );
    assert!(
        pair_batches(&cards, &[[0, 1]], "gpt-5", "cross", 1)
            .unwrap_err()
            .contains("1 token")
    );
    assert_eq!(cards[0].character.description, "资料");
}

#[test]
fn global_candidates_cross_shards_but_do_not_create_merge_edges() {
    let cards = vec![
        card("林青", "在白鹭街经营书店", 5),
        card("阿青", "在白鹭街经营书店", 2),
        card("林青的父亲", "父亲从外地返乡", 1),
    ];
    let mut previous = vec![batch("discover"), batch("discover")];
    previous[0].character_indices = vec![0, 2];
    previous[1].character_indices = vec![1];
    assert!(cross_batch_pairs(&cards, &previous).contains(&[0, 1]));
    assert!(previous.iter().all(|b| b.edges.is_empty()));
}

#[test]
fn canonical_is_most_frequent_and_verification_requires_direct_evidence() {
    let cards = vec![card("甲", "", 2), card("乙", "", 8), card("丙", "", 3)];
    let edge = |source, target| CharacterMergeEdge {
        source,
        target,
        reason: "明确互称".into(),
        evidence_ids: vec![format!("{source}:profile"), format!("{target}:profile")],
    };
    assert_eq!(
        canonical_pairs(&cards, &[edge(0, 2), edge(2, 1)]),
        vec![[2, 1], [0, 1]]
    );
    let batches = pair_batches(&cards, &[[0, 1]], "gpt-5", "verify", 10_000).unwrap();
    assert!(
        parse_edges(
            &serde_json::json!({"same":[edge(0,1)]}).to_string(),
            &cards,
            &batches[0]
        )
        .is_ok()
    );
    assert!(
        parse_edges(
            &serde_json::json!({"same":[edge(1,0)]}).to_string(),
            &cards,
            &batches[0]
        )
        .is_err()
    );
    assert!(
        parse_edges(
            &serde_json::json!({"same":[edge(0,2)]}).to_string(),
            &cards,
            &batches[0]
        )
        .is_err()
    );
    let mut invalid = edge(0, 1);
    invalid.evidence_ids = vec!["0:profile".into(), "999:profile".into()];
    assert!(
        parse_edges(
            &serde_json::json!({"same":[invalid]}).to_string(),
            &cards,
            &batches[0]
        )
        .is_err()
    );
    assert!(
        parse_edges("{\"same\":[]}", &cards, &batches[0])
            .unwrap()
            .is_empty()
    );
}
