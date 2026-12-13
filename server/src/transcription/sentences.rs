use serde_json::{Value, json};

use super::protocol::{Utterance, Word};

pub(super) fn segments(turn: Utterance) -> Vec<Value> {
    let segment = |text: &str, start, end| json!({"speaker": turn.speaker, "startMs": start, "endMs": end, "text": text});
    let Some(words) = turn.words.as_deref().filter(|words| !words.is_empty()) else {
        return vec![segment(&turn.text, turn.start, turn.end)];
    };

    // Slice the original text so spaces, punctuation and CJK typography survive tokenization.
    // An adapter may report a formatted transcript that no longer matches its timed words.
    let Some(offsets) = word_offsets(&turn.text, words) else {
        return vec![segment(&turn.text, turn.start, turn.end)];
    };
    let mut result = Vec::new();
    let mut first = 0;
    for (i, word) in words.iter().enumerate() {
        let text = turn.text[offsets[first]..offsets[i + 1]].trim();
        let start = words[first].start;
        if let Some(next) = words.get(i + 1)
            && next.start.saturating_sub(word.end) < 1200
            && word.end - start < 20_000
            && text.chars().count() < 160
            && !sentence_end(text, &next.text)
        {
            continue;
        }
        result.push(segment(text, start, word.end));
        first = i + 1;
    }
    result
}

fn word_offsets(text: &str, words: &[Word]) -> Option<Vec<usize>> {
    let mut offsets = Vec::with_capacity(words.len() + 1);
    let mut cursor = 0;
    let mut previous = 0;
    for word in words {
        let token = word.text.trim();
        if token.is_empty() || word.start < previous || word.start > word.end {
            return None;
        }
        let start = cursor + text[cursor..].find(token)?;
        if text[cursor..start].contains(char::is_alphanumeric) {
            return None;
        }
        offsets.push(if cursor == 0 { 0 } else { start });
        cursor = start + token.len();
        previous = word.start;
    }
    if text[cursor..].contains(char::is_alphanumeric) {
        return None;
    }
    offsets.push(text.len());
    Some(offsets)
}

fn sentence_end(text: &str, next: &str) -> bool {
    let text = text.trim_end_matches(['”', '’', '"', '\'', '」', '』', ')', '）', '】']);
    if text.ends_with(['。', '！', '？', '!', '?', '…']) {
        return true;
    }
    let Some(stem) = text.strip_suffix('.') else {
        return false;
    };
    if stem.ends_with(|c: char| c.is_ascii_digit())
        && next.starts_with(|c: char| c.is_ascii_digit())
    {
        return false;
    }
    let last = stem.split_whitespace().next_back().unwrap_or_default();
    !matches!(
        last.to_ascii_lowercase().as_str(),
        "mr" | "mrs" | "ms" | "dr" | "prof" | "e.g" | "i.e"
    ) && !(last.ends_with(|c: char| c.is_ascii_uppercase())
        && (last.len() == 1 || last.contains('.')))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respects_abbreviations_decimals_and_pauses_without_guessing_word_times() {
        let turn: Utterance = serde_json::from_value(json!({
            "speaker":"A", "start":0, "end":5100, "text":"Dr. Lee paid 3.50. 嗯 好",
            "words":[
                {"text":"Dr", "start":10, "end":100},
                {"text":"Lee", "start":105, "end":300},
                {"text":"paid", "start":400, "end":600},
                {"text":"3.50", "start":700, "end":1500},
                {"text":"嗯", "start":1600, "end":1800},
                {"text":"好", "start":4100, "end":5030}
            ]
        }))
        .unwrap();
        let cues = segments(turn);
        assert_eq!(cues.len(), 3);
        assert_eq!(cues[0]["text"], "Dr. Lee paid 3.50.");
        assert_eq!(cues[1]["endMs"], 1800);
        assert_eq!(cues[2]["startMs"], 4100);
    }

    #[test]
    fn incomplete_words_preserve_the_full_turn_and_its_original_times() {
        let turn = Utterance {
            speaker: "B".into(),
            start: 70,
            end: 1450,
            text: "One. Two.".into(),
            words: Some(vec![Word {
                text: "One.".into(),
                start: 91,
                end: 370,
            }]),
        };
        assert_eq!(
            segments(turn),
            vec![json!({"speaker":"B","startMs":70,"endMs":1450,"text":"One. Two."})]
        );
    }
}
