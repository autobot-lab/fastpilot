use e18_b1::{Ctx, run};

#[tokio::main]
async fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ctx = Ctx {
        socket: "/var/run/usbmuxd".into(),
        curl_test_args: Vec::new(),
    };
    match run(&args, &ctx, &mut std::io::stdout()).await {
        true => 0.into(),
        false => 1.into(),
    }
}
