use std::env;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct CoreConfig {
    pub app_port: u16,
    pub app_env: String,
    pub database_url: String,
    pub upload_dir: PathBuf,
    pub public_base_url: String,
    pub jwt_secret: String,
    pub jwt_expiry_hours: i64,
    pub mqtt_broker: String,
    pub mqtt_client_id: String,
    pub mqtt_username: String,
    pub mqtt_password: String,
}

impl CoreConfig {
    pub fn load() -> Self {
        let _ = dotenvy::dotenv();
        let app_port = env::var("APP_PORT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(8081);
        let app_env = env::var("APP_ENV").unwrap_or_else(|_| "development".to_string());
        let database_url =
            env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite://domos.db?mode=rwc".to_string());
        let upload_dir =
            PathBuf::from(env::var("UPLOAD_DIR").unwrap_or_else(|_| "./uploads".to_string()));
        let public_base_url = env::var("PUBLIC_BASE_URL")
            .unwrap_or_else(|_| format!("http://127.0.0.1:{app_port}"));
        let jwt_secret =
            env::var("JWT_SECRET").unwrap_or_else(|_| "domos-dev-jwt-secret".to_string());
        let jwt_expiry_hours = env::var("JWT_EXPIRY_HOURS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(168);
        let mqtt_broker = env::var("MQTT_BROKER").unwrap_or_default();
        let mqtt_client_id =
            env::var("MQTT_CLIENT_ID").unwrap_or_else(|_| "domos-core-rust".to_string());
        let mqtt_username = env::var("MQTT_USERNAME").unwrap_or_default();
        let mqtt_password = env::var("MQTT_PASSWORD").unwrap_or_default();

        Self {
            app_port,
            app_env,
            database_url,
            upload_dir,
            public_base_url: public_base_url.trim_end_matches('/').to_string(),
            jwt_secret,
            jwt_expiry_hours,
            mqtt_broker,
            mqtt_client_id,
            mqtt_username,
            mqtt_password,
        }
    }

    pub fn public_origin(&self) -> String {
        if let Ok(parsed) = url::Url::parse(&self.public_base_url) {
            if let Some(host) = parsed.host_str() {
                return match parsed.port() {
                    Some(port) => format!("{}://{}:{}", parsed.scheme(), host, port),
                    None => format!("{}://{}", parsed.scheme(), host),
                };
            }
        }
        self.public_base_url.clone()
    }
}
