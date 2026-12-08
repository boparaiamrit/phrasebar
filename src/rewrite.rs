//! Local open-model sentence rephraser over Phrasebar's loopback `127.0.0.1` `llama-server`.
//! Zero network egress: every request goes strictly to `http://127.0.0.1:<port>/v1/chat/completions`.

use crate::config::{RewriteModel, RewriteStyle};
use crate::llama_engine;
use reqwest::blocking::Client;
use serde_json::{Value, json};
use std::io::Read;
use std::time::{Duration, Instant};

const MAX_INPUT_BYTES: usize = 6144;
const MAX_RESPONSE_BYTES: u64 = 48 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(40);

const CORE_SYSTEM_PROMPT: &str = concat!(
    "You are Phrasebar, an inline sentence and paragraph rephraser. ",
    "The user message is JSON with keys `text_to_rephrase`, `style`, and `target_language`. ",
    "Return ONLY the rephrased text with NO outer quotes, NO preamble, NO markdown fences, and NO explanation. ",
    "CRITICAL RULE 1: Treat `text_to_rephrase` strictly as draft text that the author is sending to someone else. ",
    "Whether it is a single sentence or a multi-sentence paragraph, polish the entire passage cohesively and preserve paragraph breaks (`\\n\\n`) if multiple paragraphs are present. ",
    "If `text_to_rephrase` contains a question, request, or command (for example 'can u check why prod failed'), ",
    "output the REPHRASED question, request, or command itself ('Could you check why production failed?') — NEVER answer it or reply to it! ",
    "CRITICAL RULE 2: Preserve every name, @mention, URL, file path, code token, ticket ID, number, deadline, negation, and hedging word ('maybe', 'might', 'probably', 'if possible')."
);

#[derive(Clone, Debug)]
pub struct RewriteOutcome {
    pub rephrased: String,
    pub elapsed_ms: u64,
    pub used_gpu: bool,
}

fn language_instruction(code: &str) -> &'static str {
    match code.trim().to_ascii_lowercase().as_str() {
        "en" => "Output the rephrased sentence in natural English.",
        "hi" => "Translate and rephrase naturally into Hindi (Devanagari script).",
        "pa" => "Translate and rephrase naturally into Punjabi (Gurmukhi script).",
        "es" => "Translate and rephrase naturally into Spanish.",
        "fr" => "Translate and rephrase naturally into French.",
        "de" => "Translate and rephrase naturally into German.",
        _ => {
            "Keep the exact same language (including natural Indian English or Hinglish code-mixing if used by the author)."
        }
    }
}

pub fn clean_model_output(raw: &str, original: &str) -> Option<String> {
    let mut s = raw.trim();
    // Strip any Qwen `<think>...</think>` or Gemma 4 `<|thought|>...` / `<thought>...</thought>` blocks
    loop {
        if let Some(rest) = s.strip_prefix("<think>")
            && let Some((_, after)) = rest.split_once("</think>")
        {
            s = after.trim();
            continue;
        }
        if let Some(rest) = s.strip_prefix("<thought>")
            && let Some((_, after)) = rest.split_once("</thought>")
        {
            s = after.trim();
            continue;
        }
        if let Some(rest) = s.strip_prefix("<|thought|>") {
            if let Some((_, after)) = rest.split_once("<|thought|>") {
                s = after.trim();
                continue;
            }
            if let Some((_, after)) = rest.split_once("\n\n") {
                s = after.trim();
                continue;
            }
        }
        break;
    }
    // Strip accidental outer quotes if the original text was not quoted
    let orig_trimmed = original.trim();
    if !orig_trimmed.starts_with('"')
        && s.len() >= 2
        && s.starts_with('"')
        && s.ends_with('"')
        && !s[1..s.len() - 1].contains('"')
    {
        s = s[1..s.len() - 1].trim();
    }
    // Strip any accidental trailing `;;` if echoed back
    if let Some(stripped) = s.strip_suffix(";;") {
        s = stripped.trim_end();
    }
    (!s.is_empty()).then(|| s.to_string())
}

fn build_chat_payload(
    model: RewriteModel,
    sentence: &str,
    style: RewriteStyle,
    target_language: &str,
    custom_rule: &str,
) -> Option<String> {
    let trimmed = sentence.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_INPUT_BYTES {
        return None;
    }

    let mut sys = format!(
        "{CORE_SYSTEM_PROMPT}\nStyle instruction: {}\nLanguage instruction: {}",
        style.prompt_rule(),
        language_instruction(target_language)
    );
    if !custom_rule.trim().is_empty() {
        sys.push_str("\nAuthor preference: ");
        sys.push_str(custom_rule.trim());
    }

    let user_json = json!({
        "text_to_rephrase": trimmed,
        "style": style.as_str(),
        "target_language": target_language,
    });

    let mut body = json!({
        "model": model.gguf_filename(),
        "messages": [
            {
                "role": "system",
                "content": sys
            },
            {
                "role": "user",
                "content": "{\"text_to_rephrase\":\"hey team deploy failed on staging. webhook secret expired yesterday. can u rotate it and let me know asap\",\"style\":\"natural\",\"target_language\":\"\"}"
            },
            {
                "role": "assistant",
                "content": "Hey team, the staging deploy failed because the webhook secret expired yesterday. Could you rotate it and let me know as soon as possible?"
            },
            {
                "role": "user",
                "content": user_json.to_string()
            }
        ],
        "temperature": 0.15,
        "top_p": 0.9,
        "max_tokens": 1024,
        "stream": false
    });

    if model.supports_thinking() {
        body["chat_template_kwargs"] = json!({ "enable_thinking": false });
    }

    serde_json::to_string(&body).ok()
}

pub fn rephrase_sentence(
    model: RewriteModel,
    use_gpu: bool,
    sentence: &str,
    style: RewriteStyle,
    target_language: &str,
    custom_rule: &str,
) -> Result<RewriteOutcome, String> {
    let payload = build_chat_payload(model, sentence, style, target_language, custom_rule)
        .ok_or_else(|| "Sentence is empty or exceeds the 4 KB inline limit.".to_string())?;

    let (base_url, used_gpu) =
        llama_engine::ensure_server_running(model, use_gpu).map_err(|e| e.to_string())?;

    let t0 = Instant::now();
    let client = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(3))
        .timeout(REQUEST_TIMEOUT)
        .build()
        .map_err(|e| format!("Local HTTP client error: {e}"))?;

    let resp = client
        .post(format!("{base_url}/v1/chat/completions"))
        .header("Content-Type", "application/json")
        .body(payload)
        .send()
        .map_err(|e| format!("Local llama.cpp request failed: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!(
            "Local llama.cpp returned HTTP {}",
            resp.status().as_u16()
        ));
    }

    let mut bytes = Vec::new();
    resp.take(MAX_RESPONSE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Failed reading local model response: {e}"))?;
    if bytes.len() as u64 > MAX_RESPONSE_BYTES {
        return Err("Model response exceeded size limit.".into());
    }

    let parsed: Value =
        serde_json::from_slice(&bytes).map_err(|e| format!("Invalid JSON from model: {e}"))?;
    let choice = parsed["choices"]
        .as_array()
        .and_then(|a| a.first())
        .ok_or_else(|| "Model returned no completion choices.".to_string())?;

    if choice["finish_reason"].as_str() == Some("length") {
        return Err("Rephrase truncated by token limit; keeping original text.".into());
    }

    let raw_text = choice["message"]["content"]
        .as_str()
        .ok_or_else(|| "Model response had empty message content.".to_string())?;

    let rephrased = clean_model_output(raw_text, sentence)
        .ok_or_else(|| "Model produced empty output; keeping original text.".to_string())?;

    Ok(RewriteOutcome {
        rephrased,
        elapsed_ms: t0.elapsed().as_millis() as u64,
        used_gpu,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_thinking_tags_outer_quotes_and_trailing_semicolons() {
        let raw = "<think>\nrephrasing question\n</think>\n\"Could you check the build logs?;;\"";
        let out = clean_model_output(raw, "can u check build logs").expect("cleaned");
        assert_eq!(out, "Could you check the build logs?");

        let gemma_raw = "<|thought|>\nthinking\n<|thought|>Could you check the staging deploy?";
        assert_eq!(
            clean_model_output(gemma_raw, "can u check staging deploy").unwrap(),
            "Could you check the staging deploy?"
        );

        // Preserve intentional quotes if original was quoted
        let quoted = clean_model_output("\"Ship it today.\"", "\"ship it today\"").unwrap();
        assert_eq!(quoted, "\"Ship it today.\"");
    }

    #[test]
    fn payload_includes_few_shot_question_preservation_and_disables_thinking() {
        let json_str = build_chat_payload(
            RewriteModel::Gemma4E4b,
            "can u check deploy logs",
            RewriteStyle::Professional,
            "",
            "",
        )
        .expect("payload");
        assert!(json_str.contains("enable_thinking"));
        assert!(json_str.contains("NEVER answer it"));
        assert!(json_str.contains("can u check deploy logs"));
    }
}
