use crate::config::CoreConfig;
use rumqttc::{AsyncClient, MqttOptions, QoS};
use serde_json::Value;
use std::time::Duration;
use url::Url;

#[derive(Clone)]
pub struct MqttPublisher {
    client: Option<AsyncClient>,
}

impl MqttPublisher {
    pub fn connect(cfg: &CoreConfig) -> Self {
        if cfg.mqtt_broker.trim().is_empty() {
            return Self { client: None };
        }
        let parsed = Url::parse(&cfg.mqtt_broker)
            .or_else(|_| Url::parse(&format!("tcp://{}", cfg.mqtt_broker)));
        let Ok(url) = parsed else {
            tracing::warn!("Invalid MQTT_BROKER URL: {}", cfg.mqtt_broker);
            return Self { client: None };
        };
        let host = url.host_str().unwrap_or("127.0.0.1").to_string();
        let port = url.port().unwrap_or(1883);

        let mut opts = MqttOptions::new(&cfg.mqtt_client_id, host, port);
        opts.set_keep_alive(Duration::from_secs(30));
        if !cfg.mqtt_username.is_empty() {
            opts.set_credentials(&cfg.mqtt_username, &cfg.mqtt_password);
        }

        let (client, mut eventloop) = AsyncClient::new(opts, 32);
        tokio::spawn(async move {
            loop {
                match eventloop.poll().await {
                    Ok(_) => {}
                    Err(err) => {
                        tracing::debug!("MQTT eventloop reconnect: {err}");
                        tokio::time::sleep(Duration::from_secs(5)).await;
                    }
                }
            }
        });

        Self {
            client: Some(client),
        }
    }

    pub async fn publish_json(&self, topic: &str, payload: &Value) {
        let Some(client) = &self.client else {
            return;
        };
        if let Ok(bytes) = serde_json::to_vec(payload) {
            if let Err(err) = client.publish(topic, QoS::AtLeastOnce, false, bytes).await {
                tracing::warn!("MQTT publish failed on {topic}: {err}");
            }
        }
    }
}
