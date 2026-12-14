//! Wi-Fi Station driver in Rust reading credentials from NVS namespace `wifi_cfg`
//! (compatible with existing DomOS C++ firmware) or compile-time env fallback.

use esp_idf_hal::modem::Modem;
use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::nvs::{EspDefaultNvsPartition, EspNvs};
use esp_idf_svc::wifi::{AuthMethod, BlockingWifi, ClientConfiguration, Configuration, EspWifi};

pub struct WifiCredentials {
    pub ssid: String,
    pub password: String,
}

pub fn load_wifi_credentials(nvs_partition: &EspDefaultNvsPartition) -> WifiCredentials {
    let mut ssid = option_env!("DOMOS_WIFI_SSID").unwrap_or("Dom_12").to_string();
    let mut password = option_env!("DOMOS_WIFI_PASS").unwrap_or("").to_string();

    if let Ok(nvs) = EspNvs::new(nvs_partition.clone(), "wifi_cfg", false) {
        let mut s_buf = [0u8; 64];
        let mut p_buf = [0u8; 64];
        if let Ok(Some(saved_ssid)) = nvs.get_str("ssid", &mut s_buf) {
            if !saved_ssid.is_empty() {
                ssid = saved_ssid.to_string();
            }
        }
        if let Ok(Some(saved_pass)) = nvs.get_str("pass", &mut p_buf) {
            password = saved_pass.to_string();
        }
    }
    WifiCredentials { ssid, password }
}

pub fn connect_wifi<'d>(
    modem: Modem<'d>,
    sysloop: EspSystemEventLoop,
    nvs: EspDefaultNvsPartition,
) -> anyhow::Result<BlockingWifi<EspWifi<'d>>> {
    let creds = load_wifi_credentials(&nvs);
    log::info!("Connecting Wi-Fi SSID: {}", creds.ssid);

    let mut wifi = BlockingWifi::wrap(
        EspWifi::new(modem, sysloop.clone(), Some(nvs))?,
        sysloop,
    )?;

    let auth = if creds.password.is_empty() {
        AuthMethod::None
    } else {
        AuthMethod::WPA2Personal
    };

    wifi.set_configuration(&Configuration::Client(ClientConfiguration {
        ssid: creds.ssid.as_str().try_into().unwrap_or_default(),
        password: creds.password.as_str().try_into().unwrap_or_default(),
        auth_method: auth,
        ..Default::default()
    }))?;

    wifi.start()?;
    wifi.connect()?;
    wifi.wait_netif_up()?;

    let ip_info = wifi.wifi().sta_netif().get_ip_info()?;
    log::info!("Wi-Fi connected! IP: {}", ip_info.ip);
    Ok(wifi)
}
