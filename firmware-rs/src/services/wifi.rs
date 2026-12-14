//! Wi-Fi Station manager in Rust matching C++ `wifi_service.cpp` 100%:
//! - Loads & saves `wifi_cfg` (`ssid`, `pass`) in NVS.
//! - Scans nearby Wi-Fi APs for the on-device Wi-Fi Setup touch UI.
//! - Applies fixed IP for `Dom_12` and DHCP for any other SSID (AGENTS.md rule).
//! - Disables Wi-Fi power save (`WIFI_PS_NONE`).

use esp_idf_hal::modem::Modem;
use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::handle::RawHandle;
use esp_idf_svc::nvs::{EspDefaultNvsPartition, EspNvs};
use esp_idf_svc::wifi::{AuthMethod, ClientConfiguration, Configuration, EspWifi};
use std::collections::HashSet;
use std::net::Ipv4Addr;
use std::str::FromStr;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct ScannedAp {
    pub ssid: String,
    pub rssi: i8,
    pub open: bool,
}

pub struct WifiManager<'d> {
    wifi: EspWifi<'d>,
    nvs: EspDefaultNvsPartition,
    current_ssid: String,
    current_ip: String,
    connected: bool,
}

fn ipv4_to_u32_le(ip: Ipv4Addr) -> u32 {
    u32::from_le_bytes(ip.octets())
}

fn configure_ip_for_ssid(netif: *mut esp_idf_sys::esp_netif_t, ssid: &str) {
    unsafe {
        let _ = esp_idf_sys::esp_netif_dhcpc_stop(netif);
    }

    if ssid != "Dom_12" {
        unsafe {
            let empty: esp_idf_sys::esp_netif_ip_info_t = std::mem::zeroed();
            let _ = esp_idf_sys::esp_netif_set_ip_info(netif, &empty);
            let _ = esp_idf_sys::esp_netif_dhcpc_start(netif);
        }
        log::info!("SSID '{ssid}' configured for DHCP");
        return;
    }

    let Some(ip_s) = option_env!("DOMOS_DEVICE_IP").filter(|s| !s.is_empty()) else {
        unsafe {
            let _ = esp_idf_sys::esp_netif_dhcpc_start(netif);
        }
        return;
    };
    let Some(gw_s) = option_env!("DOMOS_GATEWAY_IP").filter(|s| !s.is_empty()) else {
        return;
    };
    let mask_s = option_env!("DOMOS_NETMASK")
        .filter(|s| !s.is_empty())
        .unwrap_or("255.255.255.0");

    if let (Ok(ip), Ok(gw), Ok(mask)) = (
        Ipv4Addr::from_str(ip_s),
        Ipv4Addr::from_str(gw_s),
        Ipv4Addr::from_str(mask_s),
    ) {
        unsafe {
            let ip_info = esp_idf_sys::esp_netif_ip_info_t {
                ip: esp_idf_sys::esp_ip4_addr_t {
                    addr: ipv4_to_u32_le(ip),
                },
                gw: esp_idf_sys::esp_ip4_addr_t {
                    addr: ipv4_to_u32_le(gw),
                },
                netmask: esp_idf_sys::esp_ip4_addr_t {
                    addr: ipv4_to_u32_le(mask),
                },
            };
            let _ = esp_idf_sys::esp_netif_set_ip_info(netif, &ip_info);

            let mut dns: esp_idf_sys::esp_netif_dns_info_t = std::mem::zeroed();
            dns.ip.type_ = esp_idf_sys::lwip_ip_addr_type_IPADDR_TYPE_V4 as u8;
            dns.ip.u_addr.ip4.addr = ipv4_to_u32_le(gw);
            let _ = esp_idf_sys::esp_netif_set_dns_info(
                netif,
                esp_idf_sys::esp_netif_dns_type_t_ESP_NETIF_DNS_MAIN,
                &mut dns,
            );
        }
        log::info!("SSID Dom_12 configured with fixed IP {ip} (gw={gw})");
    }
}

impl<'d> WifiManager<'d> {
    pub fn new(
        modem: Modem<'d>,
        sysloop: EspSystemEventLoop,
        nvs: EspDefaultNvsPartition,
    ) -> anyhow::Result<Self> {
        let mut wifi = EspWifi::new(modem, sysloop, Some(nvs.clone()))?;
        wifi.set_configuration(&Configuration::Client(ClientConfiguration::default()))?;
        wifi.start()?;
        unsafe {
            let _ = esp_idf_sys::esp_wifi_set_ps(esp_idf_sys::wifi_ps_type_t_WIFI_PS_NONE);
        }
        Ok(Self {
            wifi,
            nvs,
            current_ssid: String::new(),
            current_ip: "--".to_string(),
            connected: false,
        })
    }

    pub fn load_saved(&self) -> (String, String) {
        let mut ssid = option_env!("DOMOS_WIFI_SSID").unwrap_or("Dom_12").to_string();
        let mut pass = option_env!("DOMOS_WIFI_PASS").unwrap_or("").to_string();
        if let Ok(nvs) = EspNvs::new(self.nvs.clone(), "wifi_cfg", false) {
            let mut s_buf = [0u8; 64];
            let mut p_buf = [0u8; 64];
            if let Ok(Some(s)) = nvs.get_str("ssid", &mut s_buf) {
                if !s.is_empty() {
                    ssid = s.to_string();
                }
            }
            if let Ok(Some(p)) = nvs.get_str("pass", &mut p_buf) {
                pass = p.to_string();
            }
        }
        (ssid, pass)
    }

    pub fn save_credentials(&self, ssid: &str, password: &str) {
        if let Ok(mut nvs) = EspNvs::new(self.nvs.clone(), "wifi_cfg", true) {
            let _ = nvs.set_str("ssid", ssid);
            let _ = nvs.set_str("pass", password);
            log::info!("Saved Wi-Fi credentials for '{ssid}' to NVS wifi_cfg");
        }
    }

    pub fn scan_networks(&mut self) -> Vec<ScannedAp> {
        let _ = self.wifi.disconnect();
        std::thread::sleep(Duration::from_millis(120));
        let mut list = Vec::new();
        if let Ok(aps) = self.wifi.scan() {
            let mut seen = HashSet::new();
            let mut sorted = aps;
            sorted.sort_by(|a, b| b.signal_strength.cmp(&a.signal_strength));
            for ap in sorted {
                let ssid = ap.ssid.to_string();
                if ssid.is_empty() || !seen.insert(ssid.clone()) {
                    continue;
                }
                let open = matches!(ap.auth_method, Some(AuthMethod::None));
                list.push(ScannedAp {
                    ssid,
                    rssi: ap.signal_strength,
                    open,
                });
                if list.len() >= 10 {
                    break;
                }
            }
        }
        list
    }

    pub fn connect_to(&mut self, ssid: &str, password: &str, save: bool) -> bool {
        if ssid.is_empty() {
            return false;
        }
        if save {
            self.save_credentials(ssid, password);
        }
        self.connected = false;
        self.current_ssid = ssid.to_string();
        self.current_ip = "--".to_string();

        log::info!(
            "Connecting Wi-Fi SSID: '{}' (password_len={})",
            ssid,
            password.len()
        );
        let _ = self.wifi.disconnect();
        configure_ip_for_ssid(self.wifi.sta_netif().handle(), ssid);

        let auth = if password.is_empty() {
            AuthMethod::None
        } else {
            AuthMethod::WPA2Personal
        };

        let cfg = Configuration::Client(ClientConfiguration {
            ssid: ssid.try_into().unwrap_or_default(),
            password: password.try_into().unwrap_or_default(),
            auth_method: auth,
            ..Default::default()
        });
        if self.wifi.set_configuration(&cfg).is_err() {
            return false;
        }
        if self.wifi.connect().is_err() {
            return false;
        }

        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline {
            if self.wifi.is_connected().unwrap_or(false) {
                if let Ok(ip_info) = self.wifi.sta_netif().get_ip_info() {
                    if !ip_info.ip.is_unspecified() {
                        self.current_ip = ip_info.ip.to_string();
                        self.connected = true;
                        log::info!("Wi-Fi connected! SSID='{}' IP={}", ssid, self.current_ip);
                        return true;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(200));
        }

        log::warn!("Wi-Fi connect timeout for '{}'", ssid);
        false
    }

    pub fn connect_saved(&mut self) -> bool {
        let (ssid, pass) = self.load_saved();
        self.connect_to(&ssid, &pass, false)
    }

    /// Start connecting to saved NVS Wi-Fi credentials asynchronously (returns in ~5ms).
    pub fn start_connect_saved(&mut self) {
        let (ssid, password) = self.load_saved();
        if ssid.is_empty() {
            return;
        }
        self.connected = false;
        self.current_ssid = ssid.clone();
        self.current_ip = "--".to_string();
        log::info!(
            "Async Wi-Fi connect started: '{}' (password_len={})",
            ssid,
            password.len()
        );
        let _ = self.wifi.disconnect();
        configure_ip_for_ssid(self.wifi.sta_netif().handle(), &ssid);
        let auth = if password.is_empty() {
            AuthMethod::None
        } else {
            AuthMethod::WPA2Personal
        };
        let cfg = Configuration::Client(ClientConfiguration {
            ssid: ssid.as_str().try_into().unwrap_or_default(),
            password: password.as_str().try_into().unwrap_or_default(),
            auth_method: auth,
            ..Default::default()
        });
        if self.wifi.set_configuration(&cfg).is_ok() {
            let _ = self.wifi.connect();
        }
    }

    /// Non-blocking poll to refresh `connected` and `current_ip` once DHCP finishes.
    pub fn poll_connected(&mut self) -> bool {
        if self.wifi.is_connected().unwrap_or(false) {
            if let Ok(ip_info) = self.wifi.sta_netif().get_ip_info() {
                if !ip_info.ip.is_unspecified() {
                    if !self.connected {
                        self.current_ip = ip_info.ip.to_string();
                        self.connected = true;
                        log::info!(
                            "Wi-Fi connected (async)! SSID='{}' IP={}",
                            self.current_ssid,
                            self.current_ip
                        );
                    }
                    return true;
                }
            }
        }
        self.connected = false;
        false
    }

    pub fn is_connected(&self) -> bool {
        self.connected && self.wifi.is_connected().unwrap_or(false)
    }

    pub fn ssid(&self) -> &str {
        if self.current_ssid.is_empty() {
            "Not connected"
        } else {
            &self.current_ssid
        }
    }

    pub fn ip(&self) -> &str {
        &self.current_ip
    }
}
