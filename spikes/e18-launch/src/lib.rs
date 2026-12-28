//! Spike E18: install and start the prebuilt iPhone runner with no Xcode and no
//! sudo. Everything goes through usbmuxd on this Mac.

use idevice::{
    IdeviceError, IdeviceService,
    dvt::xctest::{TestConfig, XCUITestService, listener::XCUITestListener},
    installation_proxy::InstallationProxyClient,
    provider::IdeviceProvider,
    usbmuxd::UsbmuxdAddr,
    utils::installation::install_bytes,
};
use std::sync::Arc;

/// What `RunnerTests.swift` reads from its environment.
pub struct RunnerEnv {
    pub port: u16,
    pub token: String,
    pub idle_exit: u64,
}

impl RunnerEnv {
    fn dict(&self) -> plist::Dictionary {
        [
            ("FASTPILOT_PORT", self.port.to_string()),
            // USB only: the runner must not listen on the phone's Wi-Fi.
            ("FASTPILOT_BIND", "loopback".into()),
            ("FASTPILOT_TOKEN", self.token.clone()),
            ("FASTPILOT_IDLE_EXIT", self.idle_exit.to_string()),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), plist::Value::String(v)))
        .collect()
    }
}

pub async fn phone(socket: &str, udid: &str) -> Result<Arc<dyn IdeviceProvider>, IdeviceError> {
    let addr = UsbmuxdAddr::UnixSocket(socket.into());
    let device = addr.connect(1).await?.get_device(udid).await?;
    Ok(Arc::new(device.to_provider(addr, "fastpilot")))
}

/// Uploads the IPA as one file. Mirroring the app folder file by file is what
/// dies with "Invalid Page" on iOS 27 (iloader #1082).
pub async fn install(phone: &dyn IdeviceProvider, ipa: Vec<u8>) -> Result<(), IdeviceError> {
    install_bytes(phone, ipa, None).await
}

/// Starts the runner and stays in it: the phone ends the test when this ends.
pub async fn run<L: XCUITestListener>(
    phone: Arc<dyn IdeviceProvider>,
    bundle_id: &str,
    env: &RunnerEnv,
    listener: &mut L,
) -> Result<(), IdeviceError> {
    let mut apps = InstallationProxyClient::connect(&*phone).await?;
    let mut cfg = TestConfig::from_installation_proxy(&mut apps, bundle_id, None).await?;
    cfg.runner_env = Some(env.dict());
    XCUITestService::new(phone).run(cfg, listener, None).await
}
