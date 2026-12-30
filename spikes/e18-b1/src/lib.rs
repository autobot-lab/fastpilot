//! Spike E18: fastpilot's runner on a real iPhone with no newer Xcode. Signs with the person's own
//! certificate and profile through Apple's `codesign`, installs, mounts this Mac's developer image
//! when none is mounted, starts XCTest, takes one screenshot, taps once, stops, and can undo it.
//! No Apple ID, no download, no sudo.

mod codesign;
mod image;
mod phone;
mod runner;
mod ticket;
mod ui;

use phone::{Phone, TESTMANAGERD, developer_mode, mounted, open, open_tunnel};
use plist::{Dictionary, Value};
use std::{
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};
use ui::{Stop, Ui};

type Res<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// The IPA from the `ios runner ipa` workflow, run 52253190810.
pub const RUNNER_SHA256: &str = "061a59ef0d31bb7a68359ec98ba1906849830b6ebd35fac1baa182eec16160a9";
pub const MAC_IMAGE: &str = "/Library/Developer/DeveloperDiskImages/iOS_DDI.dmg";

const HELP: &str = "\
e18-b1 [--phone N] <command>

  check                     look for the phone, Developer Mode, a certificate and a profile that fit.
                            Changes nothing.
  check-mac                 the same for the certificate and the profile only. Asks no phone.
  image                     say if a developer image is mounted. Changes nothing.
  services                  open the tunnel, list the services, look for testmanagerd. Changes nothing.
  show-developer-mode       make the Developer Mode switch appear in Settings. It does not turn it on.
  run <runner.ipa> <folder> sign, install, mount if needed, start, one screenshot, one tap, stop.
                            <folder> keeps screen.jpg and the list for undo.
  undo <folder>             remove the runner, unmount the image if `run` mounted it.
";

/// What differs between a real run and a test. The command line cannot reach any of it.
pub struct Ctx {
    pub socket: PathBuf,
    pub home: PathBuf,
    pub mac_image: PathBuf,
    pub runner_sha256: String,
    /// How long the runner may take to answer.
    pub start_limit: Duration,
    /// Tests only: send the signing request to a local fake of Apple's server.
    pub curl_test_args: Vec<String>,
    /// Tests only: take a certificate that macOS does not trust.
    pub self_made_certificate: bool,
}

/// Runs one command. True when every step passed.
pub async fn run(args: &[String], ctx: &Ctx, out: &mut (dyn Write + Send)) -> bool {
    let mut ui = Ui::new(out);
    let mut args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut number = None;
    if let Some(i) = args.iter().position(|a| *a == "--phone") {
        number = args.get(i + 1).and_then(|n| n.parse().ok());
        if number.is_none() {
            ui.fail("--phone needs the number of the phone");
            return false;
        }
        args.drain(i..i + 2);
    }
    let ui = &mut ui;
    let done = match args[..] {
        ["check"] => check(ui, ctx, number).await,
        ["check-mac"] => codesign::find(ui, ctx, None).await.map(drop),
        ["image"] => image_state(ui, ctx, number).await,
        ["services"] => services(ui, ctx, number).await,
        ["show-developer-mode"] => match open(ui, ctx, number).await {
            Ok(phone) => phone::show_developer_mode(ui, &phone).await,
            Err(stop) => Err(stop),
        },
        ["run", ipa, work] => whole_run(ui, ctx, number, ipa.as_ref(), work.as_ref()).await,
        ["undo", work] => undo(ui, ctx, number, work.as_ref()).await,
        _ => {
            HELP.lines().for_each(|l| ui.line(l));
            Err(Stop)
        }
    };
    done.is_ok()
}

async fn check(ui: &mut Ui<'_>, ctx: &Ctx, number: Option<u32>) -> Result<(), Stop> {
    let phone = open(ui, ctx, number).await?;
    developer_mode(ui, &phone).await?;
    codesign::find(ui, ctx, Some(&phone.udid)).await.map(drop)
}

async fn image_state(ui: &mut Ui<'_>, ctx: &Ctx, number: Option<u32>) -> Result<(), Stop> {
    let phone = open(ui, ctx, number).await?;
    let mut tunnel = open_tunnel(ui, &phone).await?;
    mounted(ui, &phone, &mut tunnel).await?;
    ui.pass(match tunnel.takes_cryptex() {
        true => "the phone wants a Cryptex image",
        false => "the phone wants a Personalized image",
    });
    Ok(())
}

async fn services(ui: &mut Ui<'_>, ctx: &Ctx, number: Option<u32>) -> Result<(), Stop> {
    let phone = open(ui, ctx, number).await?;
    let tunnel = open_tunnel(ui, &phone).await?;
    let mut names: Vec<&String> = tunnel.rsd.services.keys().collect();
    names.sort();
    names.iter().for_each(|n| ui.line(&format!("      {n}")));
    ui.pass(&format!("{} services", names.len()));
    testmanagerd(ui, &tunnel)
}

fn testmanagerd(ui: &mut Ui<'_>, tunnel: &phone::Tunnel) -> Result<(), Stop> {
    if !tunnel.rsd.services.contains_key(TESTMANAGERD) {
        ui.fail("the phone does not offer testmanagerd. It comes with the developer image");
        return Err(Stop);
    }
    ui.pass("the phone offers testmanagerd");
    Ok(())
}

/// Everything that changes nothing on the phone comes first.
async fn whole_run(
    ui: &mut Ui<'_>,
    ctx: &Ctx,
    number: Option<u32>,
    ipa: &Path,
    work: &Path,
) -> Result<(), Stop> {
    let phone = open(ui, ctx, number).await?;
    let mut done = ui
        .step("open the work folder", async {
            codesign::work_folder(work)?;
            match Done::read(work)? {
                Some(done) if done.phone != Done::phone_hash(&phone) => {
                    Err("it belongs to a run on another iPhone. Undo that one first".into())
                }
                Some(done) => Ok(done),
                None => Ok(Done::new(&phone)),
            }
        })
        .await?;
    developer_mode(ui, &phone).await?;
    runner::none_running(ui, &phone, Duration::ZERO).await?;
    let identity = codesign::find(ui, ctx, Some(&phone.udid)).await?;
    if ![String::new(), identity.bundle_id.clone()].contains(&done.bundle_id) {
        ui.fail(
            "an earlier run in this folder installed the runner under another id. Undo it first",
        );
        return Err(Stop);
    }
    let ipa = codesign::sign(ui, ctx, &identity, ipa, work).await?;

    let mut tunnel = open_tunnel(ui, &phone).await?;
    if mounted(ui, &phone, &mut tunnel).await?.is_none() {
        if tunnel.takes_cryptex() {
            ui.fail(
                "this iPhone wants a Cryptex image, and taking one off again is not proven. Let \
                 Xcode or MobAI mount its image once, then run this again",
            );
            return Err(Stop);
        }
        mac_image(ui, ctx, &phone, work, &mut done).await?;
        if mounted(ui, &phone, &mut tunnel).await?.is_none() {
            ui.fail("the phone took the image but does not list it as mounted");
            return Err(Stop);
        }
        // The list of services is made when the tunnel opens, and the phone needs a moment.
        for _ in 0..5 {
            tunnel = open_tunnel(ui, &phone).await?;
            if tunnel.rsd.services.contains_key(TESTMANAGERD) {
                break;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }
    testmanagerd(ui, &tunnel)?;
    drop(tunnel);

    // Written before the change: a cut off install must be undone too.
    done.bundle_id = identity.bundle_id.clone();
    ui.step("write the list for undo", async { done.write(work) })
        .await?;
    runner::install(ui, &phone, ipa).await?;
    runner::session(ui, &phone, &identity.bundle_id, ctx.start_limit, work).await?;
    ui.pass("the whole way works. `undo` with the same folder takes it off the iPhone again");
    Ok(())
}

/// Opens the image that Xcode put on this Mac, read-only, and mounts it on the phone.
async fn mac_image(
    ui: &mut Ui<'_>,
    ctx: &Ctx,
    phone: &Phone,
    work: &Path,
    done: &mut Done,
) -> Result<(), Stop> {
    if !ctx.mac_image.is_file() {
        ui.fail(
            "no developer image is mounted and this Mac has none. Let Xcode or MobAI mount its \
             image once, then run this again. Nothing is downloaded here",
        );
        return Err(Stop);
    }
    let at = work.join("image");
    let hdiutil =
        |args: Vec<std::ffi::OsString>| codesign::tool(ctx, "/usr/bin/hdiutil", args, work);
    ui.step("open this Mac's developer image", async {
        if at.exists() {
            // Left by a run that was cut off.
            let _ = hdiutil(vec!["detach".into(), (&at).into()]).await;
        }
        std::fs::create_dir_all(&at)?;
        let mut args: Vec<std::ffi::OsString> = Vec::new();
        args.extend(["attach", "-readonly", "-nobrowse", "-noautoopen"].map(Into::into));
        args.extend(["-mountpoint".into(), (&at).into(), (&ctx.mac_image).into()]);
        hdiutil(args).await
    })
    .await?;
    done.mounted = true;
    let result = match ui
        .step("write the list for undo", async { done.write(work) })
        .await
    {
        Ok(()) => phone::mount(ui, ctx, phone, &at.join("Restore")).await,
        Err(stop) => Err(stop),
    };
    // macOS can say "busy" for a moment.
    let mut closed = Err("".into());
    for _ in 0..5 {
        closed = hdiutil(vec!["detach".into(), "-force".into(), (&at).into()]).await;
        if closed.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    if closed.is_err() {
        ui.line("NOTE  this Mac's developer image is still open. `hdiutil detach` closes it");
    }
    let _ = std::fs::remove_dir(&at);
    result
}

async fn undo(ui: &mut Ui<'_>, ctx: &Ctx, number: Option<u32>, work: &Path) -> Result<(), Stop> {
    let done = ui
        .step("read the list for undo", async { Done::read(work) })
        .await?;
    let Some(done) = done else {
        ui.pass("this folder has no list of a run, nothing to undo");
        return Ok(());
    };
    let phone = open(ui, ctx, number).await?;
    if done.phone != Done::phone_hash(&phone) {
        ui.fail("the run in this folder was on another iPhone");
        return Err(Stop);
    }
    if !done.bundle_id.is_empty() {
        ui.hide(&done.bundle_id);
        runner::uninstall(ui, &phone, &done.bundle_id).await?;
    }
    if done.mounted {
        phone::unmount(ui, &phone).await?;
    }
    ui.step("remove the list for undo", async {
        Ok(std::fs::remove_file(work.join(Done::FILE))?)
    })
    .await?;
    ui.pass("everything that `run` changed on the iPhone is undone");
    Ok(())
}

/// What `run` changed on the phone, kept in the work folder until `undo`.
struct Done {
    /// A hash: the phone's id itself is never written down.
    phone: String,
    bundle_id: String,
    mounted: bool,
}

impl Done {
    const FILE: &str = "undo.plist";

    fn new(phone: &Phone) -> Self {
        Self {
            phone: Self::phone_hash(phone),
            bundle_id: String::new(),
            mounted: false,
        }
    }

    fn phone_hash(phone: &Phone) -> String {
        image::sha256(phone.udid.as_bytes())
    }

    fn read(work: &Path) -> Res<Option<Self>> {
        let path = work.join(Self::FILE);
        if !path.exists() {
            return Ok(None);
        }
        let d: Dictionary = plist::from_file(path)?;
        let text = |key: &str| d.get(key).and_then(Value::as_string).map(String::from);
        let done = || {
            Some(Self {
                phone: text("phone")?,
                bundle_id: text("bundle")?,
                mounted: d.get("mounted")?.as_boolean()?,
            })
        };
        Ok(Some(done().ok_or("the list for undo is damaged")?))
    }

    fn write(&self, work: &Path) -> Res<()> {
        let mut d = Dictionary::new();
        d.insert("phone".into(), self.phone.as_str().into());
        d.insert("bundle".into(), self.bundle_id.as_str().into());
        d.insert("mounted".into(), self.mounted.into());
        Ok(plist::to_file_xml(work.join(Self::FILE), &d)?)
    }
}
