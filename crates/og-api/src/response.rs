use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct LanguagesResponse {
    pub name: String,
    pub code: String,
    #[serde(rename = "longCode")]
    pub long_code: String,
}

#[derive(Debug, Serialize)]
pub struct VersionResponse {
    pub name: String,
    pub version: String,
    #[serde(rename = "apiVersion")]
    pub api_version: i32,
}

#[derive(Debug, Serialize)]
pub struct InfoResponse {
    pub name: String,
    pub version: String,
    #[serde(rename = "apiVersion")]
    pub api_version: i32,
    #[serde(rename = "maxTextLength")]
    pub max_text_length: usize,
    pub premium: bool,
}

#[derive(Debug, Serialize)]
pub struct ConfigInfoResponse {
    pub software: ConfigInfoSoftware,
    pub parameter: ConfigInfoParameter,
    pub rules: Vec<ConfigInfoRule>,
}

#[derive(Debug, Serialize)]
pub struct ConfigInfoSoftware {
    pub name: String,
    pub version: String,
    #[serde(rename = "buildDate")]
    pub build_date: String,
    pub premium: bool,
}

#[derive(Debug, Serialize)]
pub struct ConfigInfoParameter {
    #[serde(rename = "maxTextLength")]
    pub max_text_length: usize,
}

#[derive(Debug, Serialize)]
pub struct ConfigInfoRule {
    #[serde(rename = "ruleId")]
    pub rule_id: String,
    pub description: String,
    #[serde(
        rename = "isDictionaryBasedSpellingRule",
        skip_serializing_if = "Option::is_none"
    )]
    pub is_dictionary_based_spelling_rule: Option<String>,
    #[serde(rename = "isDefaultOff", skip_serializing_if = "Option::is_none")]
    pub is_default_off: Option<String>,
    #[serde(rename = "categoryId")]
    pub category_id: String,
    #[serde(rename = "categoryName")]
    pub category_name: String,
    #[serde(rename = "locQualityIssueType")]
    pub loc_quality_issue_type: String,
    #[serde(rename = "isTextLevelRule", skip_serializing_if = "Option::is_none")]
    pub is_text_level_rule: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct WordsResponse {
    pub words: Vec<String>,
    pub offset: usize,
    pub limit: usize,
}

#[derive(Debug, Serialize)]
pub struct WordMutationResponse {
    pub status: String,
    pub word: String,
}

#[derive(Debug, Serialize)]
pub struct WordAddedResponse {
    pub added: bool,
}

#[derive(Debug, Serialize)]
pub struct WordDeletedResponse {
    pub deleted: bool,
}

#[derive(Debug, Serialize)]
pub struct UserInfoResponse {
    pub id: u64,
    #[serde(rename = "firstName")]
    pub first_name: String,
    #[serde(rename = "lastName")]
    pub last_name: String,
    pub email: Option<String>,
    #[serde(rename = "isPremium")]
    pub is_premium: bool,
    #[serde(rename = "isAnonymous")]
    pub is_anonymous: bool,
}

#[derive(Debug, Serialize)]
pub struct MaxTextLengthResponse {
    #[serde(rename = "maxTextLength")]
    pub max_text_length: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::MAX_TEXT_LENGTH;

    #[test]
    fn languages_response_renames_long_code() {
        let json = serde_json::to_value(LanguagesResponse {
            name: "English (US)".to_string(),
            code: "en".to_string(),
            long_code: "en-US".to_string(),
        })
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({"name": "English (US)", "code": "en", "longCode": "en-US"})
        );
    }

    #[test]
    fn version_response_renames_api_version() {
        let json = serde_json::to_value(VersionResponse {
            name: "OpenGrammar".to_string(),
            version: "0.1.0".to_string(),
            api_version: 2,
        })
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({"name": "OpenGrammar", "version": "0.1.0", "apiVersion": 2})
        );
    }

    #[test]
    fn info_response_renames_api_version_and_max_text_length() {
        let json = serde_json::to_value(InfoResponse {
            name: "OpenGrammar".to_string(),
            version: "0.1.0".to_string(),
            api_version: 2,
            max_text_length: MAX_TEXT_LENGTH,
            premium: false,
        })
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "name": "OpenGrammar",
                "version": "0.1.0",
                "apiVersion": 2,
                "maxTextLength": MAX_TEXT_LENGTH,
                "premium": false,
            })
        );
    }

    fn sample_config_rule() -> ConfigInfoRule {
        ConfigInfoRule {
            rule_id: "MORFOLOGIK_RULE_EN_US".to_string(),
            description: "Possible spelling mistake".to_string(),
            is_dictionary_based_spelling_rule: Some("yes".to_string()),
            is_default_off: Some("yes".to_string()),
            category_id: "TYPOS".to_string(),
            category_name: "Possible Typo".to_string(),
            loc_quality_issue_type: "misspelling".to_string(),
            is_text_level_rule: None,
        }
    }

    #[test]
    fn config_info_response_has_java_shape_and_omits_optional_yes_fields() {
        let json = serde_json::to_value(ConfigInfoResponse {
            software: ConfigInfoSoftware {
                name: "OpenGrammar".to_string(),
                version: "0.1.0".to_string(),
                build_date: "2026-01-01 00:00".to_string(),
                premium: false,
            },
            parameter: ConfigInfoParameter {
                max_text_length: MAX_TEXT_LENGTH,
            },
            rules: vec![sample_config_rule()],
        })
        .unwrap();
        assert_eq!(json["software"]["name"], "OpenGrammar");
        assert_eq!(json["software"]["premium"], false);
        assert!(json["software"]["buildDate"].is_string());
        assert_eq!(json["parameter"]["maxTextLength"], MAX_TEXT_LENGTH);
        let rule = &json["rules"][0];
        assert_eq!(rule["ruleId"], "MORFOLOGIK_RULE_EN_US");
        assert_eq!(rule["isDictionaryBasedSpellingRule"], "yes");
        assert_eq!(rule["isDefaultOff"], "yes");
        assert_eq!(rule["categoryId"], "TYPOS");
        assert_eq!(rule["categoryName"], "Possible Typo");
        assert_eq!(rule["locQualityIssueType"], "misspelling");
        assert!(rule.get("isTextLevelRule").is_none());
        assert!(rule.get("minToCheckParagraph").is_none());

        let mut plain = sample_config_rule();
        plain.is_dictionary_based_spelling_rule = None;
        plain.is_default_off = None;
        plain.is_text_level_rule = Some("yes".to_string());
        let json = serde_json::to_value(plain).unwrap();
        assert!(json.get("isDictionaryBasedSpellingRule").is_none());
        assert!(json.get("isDefaultOff").is_none());
        assert_eq!(json["isTextLevelRule"], "yes");
    }

    #[test]
    fn words_and_user_responses_serialize_expected_fields() {
        let json = serde_json::to_value(WordsResponse {
            words: vec!["alpha".to_string()],
            offset: 0,
            limit: 10,
        })
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({"words": ["alpha"], "offset": 0, "limit": 10})
        );
        let json = serde_json::to_value(WordMutationResponse {
            status: "added".to_string(),
            word: "alpha".to_string(),
        })
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({"status": "added", "word": "alpha"})
        );
        assert_eq!(
            serde_json::to_value(WordAddedResponse { added: true }).unwrap(),
            serde_json::json!({"added": true})
        );
        assert_eq!(
            serde_json::to_value(WordDeletedResponse { deleted: false }).unwrap(),
            serde_json::json!({"deleted": false})
        );
        let json = serde_json::to_value(UserInfoResponse {
            id: 0,
            first_name: "Anonymous".to_string(),
            last_name: "User".to_string(),
            email: None,
            is_premium: false,
            is_anonymous: true,
        })
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "id": 0,
                "firstName": "Anonymous",
                "lastName": "User",
                "email": null,
                "isPremium": false,
                "isAnonymous": true,
            })
        );
    }

    #[test]
    fn max_text_length_response_renames_its_field() {
        let json = serde_json::to_value(MaxTextLengthResponse {
            max_text_length: MAX_TEXT_LENGTH,
        })
        .unwrap();
        assert_eq!(json, serde_json::json!({"maxTextLength": MAX_TEXT_LENGTH}));
    }
}
