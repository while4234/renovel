use runtime_contracts::listening::SpeechSentence;
use unicode_segmentation::UnicodeSegmentation;

/// Offsets address the original display string, not its normalized pronunciation.
pub fn split_sentences(text: &str) -> Vec<SpeechSentence> {
    let mut result = Vec::new();
    let mut start = 0;
    let mut units = 0;
    let mut count = 0;
    let mut pending = false;
    let mut buffer = String::new();
    let flush = |result: &mut Vec<SpeechSentence>, buffer: &mut String, start: usize| {
        if !buffer.chars().any(char::is_alphanumeric) {
            buffer.clear();
            return;
        }
        let leading = buffer
            .chars()
            .take_while(|c| c.is_whitespace())
            .map(char::len_utf16)
            .sum::<usize>();
        let body = buffer.trim().to_owned();
        result.push(SpeechSentence {
            index: result.len(),
            start_utf16: start + leading,
            end_utf16: start + leading + body.encode_utf16().count(),
            text: body,
        });
        buffer.clear();
    };
    for grapheme in text.graphemes(true) {
        let closing = grapheme.chars().all(|c| "”’」』）)]\"'".contains(c));
        // Short clauses cap the cold-start work and avoid a long third chunk
        // exhausting the audio prepared during two very short opening chunks.
        let limit = if result.is_empty() { 28 } else { 56 };
        if (pending && !closing) || count >= limit {
            flush(&mut result, &mut buffer, start);
            start = units;
            count = 0;
            pending = false;
        }
        buffer.push_str(grapheme);
        count += 1;
        units += grapheme.encode_utf16().count();
        if grapheme.contains(['。', '！', '？', '!', '?', '\n', ';', '；'])
            || (count >= 20 && grapheme.contains(['，', ',', '、', '：', ':']))
        {
            pending = true;
        }
    }
    flush(&mut result, &mut buffer, start);
    result
}

pub fn sentence_at(sentences: &[SpeechSentence], offset: usize) -> usize {
    sentences
        .iter()
        .position(|sentence| offset < sentence.end_utf16)
        .unwrap_or_else(|| sentences.len().saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_utf16_offsets_survive_emoji_repeated_prose_and_quotes() {
        let text = "  😀他说：“你好！”\r\n你好！再见。";
        let sentences = split_sentences(text);
        assert_eq!(
            sentences
                .iter()
                .map(|s| s.text.as_str())
                .collect::<Vec<_>>(),
            ["😀他说：“你好！”", "你好！", "再见。"]
        );
        let units = text.encode_utf16().collect::<Vec<_>>();
        for sentence in &sentences {
            assert_eq!(
                String::from_utf16(&units[sentence.start_utf16..sentence.end_utf16]).unwrap(),
                sentence.text
            );
        }
        assert_eq!(sentence_at(&sentences, sentences[1].start_utf16), 1);
    }
    #[test]
    fn bounded_sentences_keep_every_grapheme() {
        let text = "长".repeat(1000);
        let parts = split_sentences(&text);
        assert!(parts.iter().all(|s| s.text.chars().count() <= 56));
        assert!(parts[0].text.chars().count() <= 28);
        assert_eq!(
            parts.iter().map(|s| s.text.as_str()).collect::<String>(),
            text
        );
        assert!(split_sentences(" \n\r\n").is_empty());
    }
}
