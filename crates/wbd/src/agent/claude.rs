//! Claude Code, through `claude -p` with stream-json in and out: one JSON
//! object per line each way, the interface Anthropic's SDK speaks. Its
//! permission prompts come over the same lines as control requests.

use protocol::{AgentCommand, Ask, Model, Offer, Picture, Tone};
use serde_json::{Value, json};
use tokio::process::Command;

use super::result_text;
use crate::fold::Update;

/// `WB_CLAUDE` names another binary. A new conversation is given its id,
/// and one Claude Code already has is resumed by it. With `asks`, it asks you
/// before it edits a file or runs a command, except `wb`, which asks you
/// itself. Without, it does anything without asking, as Pi does.
pub fn command(
    id: &str,
    resume: bool,
    model: Option<&str>,
    effort: Option<&str>,
    asks: bool,
) -> Command {
    let mut command = program();
    match asks {
        true => command.args(["--allowedTools", "Bash(wb:*)"]),
        false => command.args(["--permission-mode", "bypassPermissions"]),
    };
    command.args([if resume { "--resume" } else { "--session-id" }, id]);
    if let Some(model) = model {
        command.args(["--model", model]);
    }
    if let Some(effort) = effort {
        command.args(["--effort", effort]);
    }
    command
}

fn program() -> Command {
    let mut command = Command::new(std::env::var("WB_CLAUDE").unwrap_or_else(|_| "claude".into()));
    command.args([
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        // What it asks you comes over the same lines.
        "--permission-prompt-tool",
        "stdio",
    ]);
    command
}

/// A request to Claude Code itself, not to the model.
fn control(id: &str, request: Value) -> String {
    json!({ "type": "control_request", "request_id": id, "request": request }).to_string()
}

/// The lines that change a running Claude Code's model and effort.
pub fn set(model: Option<&str>, effort: Option<&str>) -> Vec<String> {
    let model = model.map(|model| {
        control(
            "wb-set-model",
            json!({ "subtype": "set_model", "model": model }),
        )
    });
    let effort = effort.map(|level| {
        let settings = json!({ "effortLevel": level });
        control(
            "wb-set-effort",
            json!({ "subtype": "apply_flag_settings", "settings": settings }),
        )
    });
    model.into_iter().chain(effort).collect()
}

/// A Claude Code with no conversation, and what to ask it to learn what it offers.
pub fn offer_asks() -> (Command, Vec<String>) {
    let asks = vec![
        control("wb-init", json!({ "subtype": "initialize" })),
        control("wb-settings", json!({ "subtype": "get_settings" })),
    ];
    (program(), asks)
}

pub fn is_offer_answer(value: &Value) -> bool {
    value["type"] == "control_response"
}

pub fn offer(answers: &[Value]) -> Offer {
    let body = |id: &str| {
        answers
            .iter()
            .map(|answer| &answer["response"])
            .find(|response| response["request_id"] == id)
            .map_or(&Value::Null, |response| &response["response"])
    };
    let (init, applied) = (body("wb-init"), &body("wb-settings")["applied"]);
    let listed = || init["models"].as_array().into_iter().flatten();
    let account = &init["account"];
    Offer {
        signed_in: ["email", "subscriptionType", "apiKeySource", "tokenSource"]
            .iter()
            .any(|key| account[*key].is_string()),
        models: listed()
            .map(|model| Model {
                id: text(model, "value"),
                name: text(model, "displayName"),
                efforts: model["supportedEffortLevels"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|level| level.as_str().map(str::to_string))
                    .collect(),
            })
            .collect(),
        // What it runs is a model's full name. Its list knows it by a short one.
        model: listed()
            .find(|model| model["resolvedModel"] == applied["model"])
            .map(|model| text(model, "value")),
        effort: applied["effort"].as_str().map(str::to_string),
        commands: init["commands"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|command| {
                Some(AgentCommand {
                    name: command["name"].as_str()?.to_string(),
                    description: command["description"].as_str().map(str::to_string),
                    hint: command["argumentHint"]
                        .as_str()
                        .filter(|hint| !hint.is_empty())
                        .map(str::to_string),
                })
            })
            .collect(),
    }
}

/// What you wrote: the pictures you put with it first, then the words, as Claude takes them.
pub fn prompt(text: &str, pictures: &[Picture]) -> String {
    let mut content: Vec<Value> = pictures
        .iter()
        .map(|p| json!({ "type": "image", "source": { "type": "base64", "media_type": p.mime, "data": p.data } }))
        .collect();
    // Pictures alone are a message too. Claude refuses words that are empty.
    if !text.is_empty() || content.is_empty() {
        content.push(json!({ "type": "text", "text": text }));
    }
    json!({
        "type": "user",
        "message": { "role": "user", "content": content },
        "parent_tool_use_id": null,
    })
    .to_string()
}

pub fn stop() -> String {
    control("wb-stop", json!({ "subtype": "interrupt" }))
}

/// Answers a permission prompt. `detail` is the tool's input as it was
/// asked about, which an allow hands back.
pub fn answer(ask: &Ask, answer: Option<&str>, detail: &Value) -> String {
    let response = match answer {
        Some("Allow") => json!({ "behavior": "allow", "updatedInput": detail }),
        _ => json!({ "behavior": "deny", "message": "You said no." }),
    };
    json!({
        "type": "control_response",
        "response": { "subtype": "success", "request_id": ask.id, "response": response },
    })
    .to_string()
}

pub fn decode(value: &Value) -> Vec<Update> {
    match value["type"].as_str().unwrap_or_default() {
        // The reply as it is written, a piece at a time.
        "stream_event" => {
            let delta = &value["event"]["delta"];
            let piece = |key: &str| delta[key].as_str().unwrap_or_default().to_string();
            match delta["type"].as_str() {
                Some("text_delta") => vec![Update::Text(piece("text"))],
                Some("thinking_delta") => vec![Update::Thinking(piece("thinking"))],
                _ => Vec::new(),
            }
        }
        // A finished part of the reply. Its text was streamed already; its tool calls are new.
        // What a command such as `/context` says is not streamed: it comes whole, from no model.
        "assistant" => {
            // A failure comes the same way, and again as the result, which shows it in red.
            let said = value["message"]["model"] == "<synthetic>"
                && value["error"].is_null()
                && value["is_api_error_message"] != true;
            blocks(value)
                .filter_map(|block| match block["type"].as_str() {
                    Some("tool_use") => Some(Update::ToolStart {
                        id: text(block, "id"),
                        name: text(block, "name"),
                        input: block["input"].clone(),
                    }),
                    Some("text") if said => Some(Update::Text(text(block, "text"))),
                    _ => None,
                })
                .collect()
        }
        // What the tools returned comes back as if you had said it.
        "user" => blocks(value)
            .filter(|block| block["type"] == "tool_result")
            .map(|block| Update::ToolEnd {
                id: text(block, "tool_use_id"),
                failed: block["is_error"] == true,
                output: result_text(&block["content"]),
            })
            .collect(),
        "result" => {
            let failed = value["is_error"] == true || value["subtype"] != "success";
            let reason = value["result"]
                .as_str()
                .filter(|reason| !reason.is_empty())
                .or(value["subtype"].as_str())
                .unwrap_or("Claude Code stopped");
            vec![Update::TurnEnd {
                error: failed.then(|| reason.to_string()),
            }]
        }
        "control_request" if value["request"]["subtype"] == "can_use_tool" => {
            let request = &value["request"];
            let input = &request["input"];
            // What it wants to do, in its own words where it gave them.
            let message = ["command", "file_path", "path", "url", "description"]
                .iter()
                .find_map(|key| input[*key].as_str())
                .map(str::to_string);
            vec![Update::Ask {
                ask: Ask {
                    id: text(value, "request_id"),
                    title: format!("Allow {}?", text(request, "tool_name")),
                    message,
                    options: vec!["Allow".into(), "Deny".into()],
                    input: false,
                },
                detail: input.clone(),
            }]
        }
        "control_cancel_request" => vec![Update::AskGone],
        // A model or effort it wouldn't change to.
        "control_response"
            if value["response"]["subtype"] == "error"
                && text(&value["response"], "request_id").starts_with("wb-set") =>
        {
            vec![Update::Notice {
                tone: Tone::Failed,
                text: format!(
                    "Claude Code didn't change it: {}",
                    text(&value["response"], "error")
                ),
            }]
        }
        _ => Vec::new(),
    }
}

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_string()
}

/// The parts of a message's content.
fn blocks(value: &Value) -> impl Iterator<Item = &Value> {
    value["message"]["content"].as_array().into_iter().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_command_says_is_shown_and_streamed_text_is_not_shown_twice() {
        let command = r#"{"type":"assistant","message":{"model":"<synthetic>","content":[{"type":"text","text":"Context Usage"}]}}"#;
        assert_eq!(
            decode(&serde_json::from_str(command).unwrap()),
            [Update::Text("Context Usage".into())]
        );
        let streamed = r#"{"type":"assistant","message":{"model":"claude-haiku-5-5","content":[{"type":"text","text":"Hello"}]}}"#;
        assert!(decode(&serde_json::from_str(streamed).unwrap()).is_empty());
    }

    #[test]
    fn a_failure_is_left_to_the_result_and_not_shown_twice() {
        let failed = r#"{"type":"assistant","error":"authentication_failed","is_api_error_message":true,"message":{"model":"<synthetic>","content":[{"type":"text","text":"Failed to authenticate"}]}}"#;
        assert!(decode(&serde_json::from_str(failed).unwrap()).is_empty());
        let result = r#"{"type":"result","subtype":"success","is_error":true,"result":"Failed to authenticate"}"#;
        assert_eq!(
            decode(&serde_json::from_str(result).unwrap()),
            [Update::TurnEnd {
                error: Some("Failed to authenticate".into())
            }]
        );
    }

    #[test]
    fn asks_before_it_acts_only_when_told_to() {
        let args = |asks| {
            command("c1", false, None, None, asks)
                .as_std()
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert!(args(false).contains("--permission-mode bypassPermissions"));
        assert!(!args(true).contains("bypassPermissions"));
        assert!(args(true).contains("--allowedTools Bash(wb:*)"));
    }

    #[test]
    fn puts_pictures_before_the_words_as_claude_takes_them() {
        let jpg = Picture {
            mime: "image/jpeg".into(),
            data: "/9j/4".into(),
        };
        let line: Value = serde_json::from_str(&prompt("What is this?", &[jpg])).unwrap();
        assert_eq!(
            line["message"]["content"],
            json!([
                { "type": "image", "source": { "type": "base64", "media_type": "image/jpeg", "data": "/9j/4" } },
                { "type": "text", "text": "What is this?" }
            ])
        );
    }

    #[test]
    fn a_permission_prompt_is_a_question_and_allow_hands_the_input_back() {
        let line = r#"{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"rm -rf build","description":"Remove the build"}}}"#;
        let updates = decode(&serde_json::from_str(line).unwrap());
        let [Update::Ask { ask, detail }] = updates.as_slice() else {
            panic!("a question");
        };
        assert_eq!(ask.title, "Allow Bash?");
        assert_eq!(ask.message.as_deref(), Some("rm -rf build"));

        let allow: Value = serde_json::from_str(&answer(ask, Some("Allow"), detail)).unwrap();
        assert_eq!(allow["response"]["request_id"], "r1");
        assert_eq!(allow["response"]["response"]["behavior"], "allow");
        assert_eq!(
            allow["response"]["response"]["updatedInput"]["command"],
            "rm -rf build"
        );
        let deny: Value = serde_json::from_str(&answer(ask, None, detail)).unwrap();
        assert_eq!(deny["response"]["response"]["behavior"], "deny");
    }

    #[test]
    fn says_what_it_offers_from_its_first_answer_and_its_settings() {
        let answers = [
            json!({ "type": "control_response", "response": { "subtype": "success", "request_id": "wb-init", "response": {
                "account": { "subscriptionType": "max" },
                "models": [
                    { "value": "default", "resolvedModel": "claude-opus-5-5", "displayName": "Default (recommended)",
                      "supportedEffortLevels": ["low", "medium", "high"] },
                    { "value": "opus", "resolvedModel": "claude-opus-5-5", "displayName": "Opus 5.5" },
                ],
                "commands": [
                    { "name": "debug", "description": "Enable debug logging", "argumentHint": "[issue description]", "builtin": true },
                    { "name": "simplify", "description": "Review the changed code", "argumentHint": "" },
                ],
            }}}),
            json!({ "type": "control_response", "response": { "subtype": "success", "request_id": "wb-settings", "response": {
                "applied": { "model": "claude-opus-5-5", "effort": "high" },
            }}}),
        ];
        assert!(answers.iter().all(is_offer_answer));
        let offer = offer(&answers);
        assert!(offer.signed_in);
        assert_eq!(offer.model.as_deref(), Some("default"));
        assert_eq!(offer.effort.as_deref(), Some("high"));
        assert_eq!(offer.models[0].efforts, ["low", "medium", "high"]);
        assert!(offer.models[1].efforts.is_empty());
        assert_eq!(offer.commands[0].name, "debug");
        assert_eq!(
            offer.commands[0].hint.as_deref(),
            Some("[issue description]")
        );
        assert_eq!(offer.commands[1].hint, None);
    }

    #[test]
    fn a_change_it_refuses_is_said() {
        let line = r#"{"type":"control_response","response":{"subtype":"error","request_id":"wb-set-model","error":"Unknown model"}}"#;
        let updates = decode(&serde_json::from_str(line).unwrap());
        let [Update::Notice { text, .. }] = updates.as_slice() else {
            panic!("a notice");
        };
        assert!(text.ends_with("Unknown model"));
        let lines = set(Some("haiku"), Some("low"));
        assert!(lines[0].contains(r#""model":"haiku""#));
        assert!(lines[1].contains(r#""effortLevel":"low""#));
    }

    #[test]
    fn a_failed_result_says_why() {
        let line =
            r#"{"type":"result","subtype":"error_during_execution","is_error":true,"result":""}"#;
        assert_eq!(
            decode(&serde_json::from_str(line).unwrap()),
            [Update::TurnEnd {
                error: Some("error_during_execution".into())
            }]
        );
    }
}
