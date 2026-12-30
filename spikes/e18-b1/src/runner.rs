//! Installs the signed runner, starts it through XCTest without xcodebuild, and talks to it.

use crate::{
    Res,
    phone::Phone,
    ui::{self, Stop, Ui},
};
use base64::Engine;
use idevice::{
    IdeviceError, IdeviceService, ReadWrite,
    dvt::xctest::{TestConfig, XCUITestService, listener::XCUITestListener},
    installation_proxy::InstallationProxyClient,
    provider::IdeviceProvider,
    usbmuxd::errors::UsbmuxdError,
    utils::installation::install_bytes,
};
use plist::{Dictionary, Value};
use serde_json::json;
use std::{path::Path, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::{Instant, sleep, timeout},
};

const PORT: u16 = 22087;
/// The biggest answer the runner sends.
const MAX_FRAME: usize = 16 << 20;

/// The IPA goes up as one file, never the app folder file by file.
pub async fn install(ui: &mut Ui<'_>, phone: &Phone, ipa: Vec<u8>) -> Result<(), Stop> {
    ui.step("install the runner", async {
        Ok(install_bytes(&phone.provider, ipa, None).await?)
    })
    .await?;
    ui.pass("the runner is installed");
    Ok(())
}

pub async fn uninstall(ui: &mut Ui<'_>, phone: &Phone, bundle_id: &str) -> Result<(), Stop> {
    ui.step("remove the runner", async {
        let mut apps = InstallationProxyClient::connect(&phone.provider).await?;
        let ids = || Some(vec![bundle_id.to_string()]);
        if apps.get_apps(None, ids()).await?.contains_key(bundle_id) {
            apps.uninstall(bundle_id, None).await?;
        }
        match apps.get_apps(None, ids()).await?.contains_key(bundle_id) {
            true => Err("the phone said yes but the runner is still there".into()),
            false => Ok(()),
        }
    })
    .await?;
    ui.pass("the runner is not on the phone");
    Ok(())
}

/// Passes when nothing on the phone answers on the runner's port.
pub async fn none_running(ui: &mut Ui<'_>, phone: &Phone, wait: Duration) -> Result<(), Stop> {
    let end = Instant::now() + wait;
    ui.step("check that no runner is running", async {
        loop {
            match phone.provider.connect(PORT).await {
                Err(IdeviceError::Usbmuxd(UsbmuxdError::ConnectionRefused)) => return Ok(()),
                Err(e) => return Err(e.into()),
                Ok(_) if Instant::now() < end => sleep(Duration::from_millis(500)).await,
                Ok(_) => {
                    return Err(
                        "another runner is still running on the phone. Stop fastpilot or \
                                Xcode, wait 5 minutes or restart the iPhone, then try again"
                            .into(),
                    );
                }
            }
        }
    })
    .await?;
    ui.pass("no runner is running on the phone");
    Ok(())
}

/// What the test session said that explains a failure.
#[derive(Default)]
struct Said(Vec<String>);

impl XCUITestListener for Said {
    async fn initialization_for_ui_testing_did_fail(
        &mut self,
        d: &str,
    ) -> Result<(), IdeviceError> {
        self.0.push(d.into());
        Err(IdeviceError::UnexpectedResponse(d.into()))
    }
    async fn did_fail_to_bootstrap(&mut self, d: &str) -> Result<(), IdeviceError> {
        self.0.push(d.into());
        Err(IdeviceError::UnexpectedResponse(d.into()))
    }
    async fn test_case_did_fail(
        &mut self,
        _class: &str,
        _method: &str,
        message: &str,
        _file: &str,
        _line: u64,
    ) -> Result<(), IdeviceError> {
        self.0.push(message.into());
        Ok(())
    }
}

/// What the person can do about a failed start, and if a second try can help without them.
fn advice(error: &str) -> (&'static str, bool) {
    let error = error.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| error.contains(w));
    if has(&[
        "explicitly trusted",
        "untrusted",
        "invalid code signature",
        "code=103",
    ]) {
        return (
            "trust the certificate in Settings > General > VPN & Device Management (the iPhone \
             needs internet for it), then run again",
            false,
        );
    }
    if has(&["be, unlocked", "is locked"]) {
        return (
            "unlock the iPhone, keep the screen on, then run again",
            false,
        );
    }
    (
        "unlock the iPhone and keep the screen on. Turn on Settings > Developer > Enable UI \
         Automation, and type the passcode if the iPhone asks. Close Xcode, MobAI and fastpilot, \
         check the cable, then run again. Still the same? Restart the iPhone. `undo` removes what \
         this run did",
        true,
    )
}

/// The library reads only plain text from the phone. An error object is not plain text, and the
/// library then gives this bare text.
fn plain(error: &IdeviceError) -> String {
    match error {
        IdeviceError::UnexpectedResponse(text) if text == "unexpected response" => {
            "the phone sent an error this tool cannot read, often \"Timed out while enabling \
             automation mode\""
                .into()
        }
        error => ui::chain(error),
    }
}

/// Starts the runner, takes one screenshot, does one tap, stops it.
pub async fn session(
    ui: &mut Ui<'_>,
    phone: &Phone,
    bundle_id: &str,
    limit: Duration,
    work: &Path,
) -> Result<(), Stop> {
    // The second try is for a session that an earlier tool left behind on the phone, and for
    // "Timed out while enabling automation mode", which often works the next time.
    for last in [false, true] {
        let error = match attempt(ui, phone, bundle_id, limit, work).await {
            Ok(()) => return Ok(()),
            Err(None) => return Err(Stop),
            Err(Some(error)) => error,
        };
        let (what, again) = advice(&error);
        if last || !again {
            ui.fail(&format!("start the runner: {error}. What to do: {what}"));
            return Err(Stop);
        }
        ui.line(&format!(
            "NOTE  the runner did not start: {error}. One more try"
        ));
        sleep(Duration::from_secs(5).min(limit)).await;
        none_running(ui, phone, Duration::from_secs(30)).await?;
    }
    unreachable!("the last try returns")
}

/// `Err(Some)` is a failed start that was not printed yet. `Err(None)` was printed.
async fn attempt(
    ui: &mut Ui<'_>,
    phone: &Phone,
    bundle_id: &str,
    limit: Duration,
    work: &Path,
) -> Result<(), Option<String>> {
    // Only this run knows the token, so no other program on this Mac can drive the runner.
    let token = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    ui.hide(&token);
    let config = async {
        let mut apps = InstallationProxyClient::connect(&phone.provider).await?;
        let mut config = TestConfig::from_installation_proxy(&mut apps, bundle_id, None).await?;
        let env = [
            ("FASTPILOT_PORT", PORT.to_string()),
            // USB only: the runner must not listen on the phone's Wi-Fi.
            ("FASTPILOT_BIND", "loopback".into()),
            ("FASTPILOT_TOKEN", token.clone()),
            // When the cable is pulled, the runner ends by itself after this many seconds.
            ("FASTPILOT_IDLE_EXIT", "300".into()),
        ];
        let env = env.map(|(k, v)| (k.to_string(), Value::String(v)));
        config.runner_env = Some(env.into_iter().collect::<Dictionary>());
        Ok(config)
    };
    let config = ui
        .step("find the installed runner", config)
        .await
        .map_err(|_| None)?;

    let provider: Arc<dyn IdeviceProvider> = Arc::new(phone.provider.clone());
    let mut said = Said::default();
    let service = XCUITestService::new(provider);
    let mut test = Box::pin(service.run(config, &mut said, None));

    // The test session runs only while it is polled, so everything below polls it too.
    let started = tokio::select! {
        ended = &mut test => Err(match ended {
            Ok(()) => "the test ended before the runner answered".to_string(),
            Err(e) => plain(&e),
        }),
        runner = timeout(limit, Runner::connect(phone, &token)) => match runner {
            Ok(runner) => runner.map_err(|e| ui::chain(&*e)),
            Err(_) => Err(format!("no answer after {} seconds", limit.as_secs())),
        },
    };
    let mut runner = match started {
        Ok(runner) => runner,
        Err(error) => {
            drop(test); // closes the session on the phone
            return Err(Some(match said.0.is_empty() {
                true => error,
                false => said.0.join("; "),
            }));
        }
    };
    ui.pass(&format!(
        "the runner answers, without xcodebuild. Screen {}",
        runner.screen()
    ));

    let used = tokio::select! {
        ended = &mut test => {
            let why = ended.err().map_or("the test ended".into(), |e| ui::chain(&e));
            ui.fail(&format!(
                "the runner stopped too early: {why}. Check the cable, then run again or `undo`"
            ));
            Err(Stop)
        }
        used = use_it(ui, &mut runner, work) => used,
    };
    used.map_err(|_| None)?;

    // After `quit` the test method returns and the phone ends the session.
    let ended = timeout(Duration::from_secs(15), &mut test).await;
    drop(test);
    if ended.is_err() {
        ui.line("NOTE  the phone did not end the test by itself, so this Mac closed the session");
    }
    none_running(ui, phone, Duration::from_secs(15))
        .await
        .map_err(|_| None)?;
    ui.pass("the runner stopped");
    Ok(())
}

async fn use_it(ui: &mut Ui<'_>, runner: &mut Runner, work: &Path) -> Result<(), Stop> {
    let size = ui
        .step("take a screenshot", async {
            let answer = runner
                .ask(json!({"cmd": "screenshot", "quality": 0.6}))
                .await?;
            let jpeg = answer["jpeg"].as_str().ok_or("no picture in the answer")?;
            let jpeg = base64::engine::general_purpose::STANDARD.decode(jpeg)?;
            if !jpeg.starts_with(&[0xFF, 0xD8]) {
                return Err("the picture is not a JPEG".into());
            }
            std::fs::write(work.join("screen.jpg"), &jpeg)?;
            Ok(jpeg.len())
        })
        .await?;
    ui.pass(&format!(
        "one screenshot, {} KB, in screen.jpg",
        size.div_ceil(1024)
    ));
    let (x, y) = (runner.width / 2.0, runner.height / 2.0);
    ui.step(
        "tap once",
        runner.ask(json!({"cmd": "tap", "x": x, "y": y})),
    )
    .await?;
    ui.pass("one tap in the middle of the screen");
    ui.step("ask the runner to stop", runner.ask(json!({"cmd": "quit"})))
        .await?;
    Ok(())
}

/// The runner's own protocol: a length, then JSON, over USB.
struct Runner {
    socket: Box<dyn ReadWrite>,
    id: u64,
    width: f64,
    height: f64,
}

impl Runner {
    /// Tries until the runner listens. The caller sets the time limit.
    async fn connect(phone: &Phone, token: &str) -> Res<Self> {
        loop {
            if let Ok(device) = phone.provider.connect(PORT).await
                && let Some(socket) = device.get_socket()
            {
                let mut runner = Self {
                    socket,
                    id: 0,
                    width: 0.0,
                    height: 0.0,
                };
                let hello = runner.ask(json!({"cmd": "hello", "token": token})).await?;
                let side = |key: &str| hello[key].as_f64().filter(|n| *n > 0.0);
                let size = side("width").zip(side("height"));
                (runner.width, runner.height) = size.ok_or("the runner did not say its size")?;
                return Ok(runner);
            }
            sleep(Duration::from_millis(500)).await;
        }
    }

    fn screen(&self) -> String {
        format!("{} x {}", self.width, self.height)
    }

    async fn ask(&mut self, mut request: serde_json::Value) -> Res<serde_json::Value> {
        const LIMIT: Duration = Duration::from_secs(30);
        self.id += 1;
        request["id"] = self.id.into();
        let body = serde_json::to_vec(&request)?;
        let answer = async {
            self.socket.write_u32(body.len() as u32).await?;
            self.socket.write_all(&body).await?;
            self.socket.flush().await?;
            let len = self.socket.read_u32().await? as usize;
            if len > MAX_FRAME {
                return Err(std::io::Error::other("the answer is too big"));
            }
            let mut answer = vec![0; len];
            self.socket.read_exact(&mut answer).await?;
            Ok(answer)
        };
        let answer = match timeout(LIMIT, answer).await {
            Ok(answer) => answer.map_err(|e| format!("the connection to the runner broke: {e}"))?,
            Err(_) => return Err("the runner did not answer in 30 seconds. Check the cable".into()),
        };
        let answer: serde_json::Value = serde_json::from_slice(&answer)?;
        if answer["id"] != self.id {
            return Err("the runner answered another question".into());
        }
        if answer["ok"] != true {
            return Err(format!("the runner said no: {}", answer["error"]).into());
        }
        Ok(answer)
    }
}

#[cfg(test)]
mod tests {
    use super::advice;

    #[test]
    fn each_known_failure_gets_its_own_advice() {
        for (error, words, again) in [
            (
                "Timed out while enabling automation mode.",
                "Enable UI",
                true,
            ),
            (
                "... has not been explicitly trusted by the user",
                "VPN & Device",
                false,
            ),
            (
                "the device was not, or could not be, unlocked",
                "unlock the",
                false,
            ),
            ("device socket io failed", "cable", true),
        ] {
            let (what, second) = advice(error);
            assert!(what.contains(words) && second == again, "{error}: {what}");
        }
    }
}
