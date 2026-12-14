use std::env;

#[derive(Debug, Clone)]
pub struct GatewayConfig {
    pub host: String,
    pub port: u16,
    pub core_backend_url: String,
    pub board_control_auth_token: String,
    pub openai_api_key: String,
    pub openai_base_url: String,
    pub openai_model: String,
    pub openrouter_api_key: String,
    pub openrouter_base_url: String,
    pub openrouter_model: String,
    pub ollama_base_url: String,
    pub tts_voice: String,
    #[allow(dead_code)]
    pub conversation_db_path: String,
}

impl GatewayConfig {
    pub fn load() -> Self {
        let _ = dotenvy::dotenv();
        Self {
            host: env::var("HOST").unwrap_or_else(|_| "0.0.0.0".into()),
            port: env::var("PORT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(8000),
            core_backend_url: env::var("CORE_BACKEND_URL")
                .unwrap_or_else(|_| "http://127.0.0.1:8081".into())
                .trim_end_matches('/')
                .to_string(),
            board_control_auth_token: env::var("BOARD_CONTROL_AUTH_TOKEN").unwrap_or_default(),
            openai_api_key: env::var("OPENAI_API_KEY").unwrap_or_default(),
            openai_base_url: env::var("OPENAI_BASE_URL")
                .unwrap_or_else(|_| "https://api.openai.com/v1".into()),
            openai_model: env::var("OPENAI_MODEL").unwrap_or_else(|_| "gpt-4o-mini".into()),
            openrouter_api_key: env::var("OPENROUTER_API_KEY").unwrap_or_default(),
            openrouter_base_url: env::var("OPENROUTER_BASE_URL")
                .unwrap_or_else(|_| "https://openrouter.ai/api/v1".into()),
            openrouter_model: env::var("OPENROUTER_MODEL")
                .unwrap_or_else(|_| "openai/gpt-4o-mini".into()),
            ollama_base_url: env::var("OLLAMA_BASE_URL")
                .unwrap_or_else(|_| "http://127.0.0.1:11434".into()),
            tts_voice: env::var("TTS_VOICE").unwrap_or_else(|_| "vi-VN-HoaiMyNeural".into()),
            conversation_db_path: env::var("CONVERSATION_DB_PATH")
                .unwrap_or_else(|_| "sqlite://data/conversations.db?mode=rwc".into()),
        }
    }
}
