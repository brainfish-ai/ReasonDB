//! Request / response types for the OpenAI-compatible Decisions API
//! (`POST /v1/decisions` via Vercel AI Gateway).

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A Decisions API request body.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionsRequest {
    pub model: String,
    pub input: DecisionsInput,
    pub questions: Vec<DecisionQuestion>,
}

/// Shared evidence for every question: plain text or a message array.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum DecisionsInput {
    Text(String),
    Messages(Vec<DecisionMessage>),
}

/// A single input message (developer / system / user).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionMessage {
    pub role: String,
    pub content: String,
}

/// One question in a decisions request (1–400 per call).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DecisionQuestion {
    Predicate {
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        instructions: String,
    },
    Choice {
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        instructions: String,
        choices: Vec<DecisionChoice>,
    },
    Score {
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        instructions: String,
        levels: Vec<DecisionScoreLevel>,
    },
}

impl DecisionQuestion {
    pub fn predicate(name: impl Into<String>, instructions: impl Into<String>) -> Self {
        Self::Predicate {
            name: Some(name.into()),
            instructions: instructions.into(),
        }
    }

    pub fn name(&self) -> Option<&str> {
        match self {
            Self::Predicate { name, .. } | Self::Choice { name, .. } | Self::Score { name, .. } => {
                name.as_deref()
            }
        }
    }

    pub fn instructions(&self) -> &str {
        match self {
            Self::Predicate { instructions, .. }
            | Self::Choice { instructions, .. }
            | Self::Score { instructions, .. } => instructions,
        }
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Predicate { .. } => "predicate",
            Self::Choice { .. } => "choice",
            Self::Score { .. } => "score",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionChoice {
    pub value: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionScoreLevel {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Response from `POST /v1/decisions`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionsResponse {
    pub model: String,
    pub answers: Vec<DecisionAnswer>,
    #[serde(default)]
    pub usage: Option<DecisionsUsage>,
    #[serde(default)]
    pub provider_metadata: Option<Value>,
}

/// Token usage from a decisions call (OpenAI-compatible field names).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DecisionsUsage {
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    #[serde(default)]
    pub total_tokens: u64,
    #[serde(default)]
    pub input_tokens_details: Option<Value>,
    #[serde(default)]
    pub output_tokens_details: Option<Value>,
}

/// One answer; order matches the request `questions` array.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DecisionAnswer {
    Predicate {
        #[serde(default)]
        name: Option<String>,
        probability: f32,
    },
    Choice {
        #[serde(default)]
        name: Option<String>,
        choice: Value,
        #[serde(default)]
        confidence: Option<f32>,
        #[serde(default)]
        probabilities: Option<Value>,
    },
    Score {
        #[serde(default)]
        name: Option<String>,
        score: f32,
        #[serde(default)]
        confidence: Option<f32>,
        #[serde(default)]
        probabilities: Option<Value>,
    },
    Refusal {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        refusal: Option<String>,
    },
}

impl DecisionAnswer {
    pub fn name(&self) -> Option<&str> {
        match self {
            Self::Predicate { name, .. }
            | Self::Choice { name, .. }
            | Self::Score { name, .. }
            | Self::Refusal { name, .. } => name.as_deref(),
        }
    }

    pub fn is_refusal(&self) -> bool {
        matches!(self, Self::Refusal { .. })
    }

    /// Predicate probability, or `None` for non-predicate / refusal.
    pub fn probability(&self) -> Option<f32> {
        match self {
            Self::Predicate { probability, .. } => Some(*probability),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_predicate_request() {
        let req = DecisionsRequest {
            model: "typesafe-ai/jev-1.14.0".into(),
            input: DecisionsInput::Text("passage text".into()),
            questions: vec![DecisionQuestion::predicate(
                "rel",
                "Is this section likely to contain the answer?",
            )],
        };
        let json = serde_json::to_value(&req).unwrap();
        assert_eq!(json["questions"][0]["type"], "predicate");
        assert_eq!(json["questions"][0]["name"], "rel");
        let back: DecisionsRequest = serde_json::from_value(json).unwrap();
        assert_eq!(back.questions.len(), 1);
    }

    #[test]
    fn parse_predicate_and_refusal_answers() {
        let raw = r#"{
            "model": "typesafe-ai/jev-1.14.0",
            "answers": [
                {"type":"predicate","name":"rel","probability":0.96},
                {"type":"refusal","name":"other"}
            ],
            "usage": {"input_tokens": 42, "output_tokens": 0, "total_tokens": 42}
        }"#;
        let resp: DecisionsResponse = serde_json::from_str(raw).unwrap();
        assert!((resp.answers[0].probability().unwrap() - 0.96).abs() < f32::EPSILON);
        assert!(resp.answers[1].is_refusal());
        assert_eq!(resp.usage.as_ref().unwrap().input_tokens, 42);
    }
}
