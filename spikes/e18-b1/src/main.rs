use e18_b1::{Ctx, MAC_IMAGE, RUNNER_SHA256, run};
use std::time::Duration;

#[tokio::main]
async fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(home) = std::env::home_dir() else {
        eprintln!("FAIL  no home folder");
        return 1.into();
    };
    let ctx = Ctx {
        socket: "/var/run/usbmuxd".into(),
        home,
        mac_image: MAC_IMAGE.into(),
        runner_sha256: RUNNER_SHA256.into(),
        start_limit: Duration::from_secs(120),
        curl_test_args: Vec::new(),
        self_made_certificate: false,
    };
    match run(&args, &ctx, &mut std::io::stdout()).await {
        true => 0.into(),
        false => 1.into(),
    }
}
