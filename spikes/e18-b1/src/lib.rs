//! Stop B1 of the E18 plan: read the phone, mount a developer image from a local folder, open the
//! tunnel, look for testmanagerd. No Apple ID, no signing, no app install, no app launch, no
//! download. Nothing here runs with sudo.

mod image;
mod sign;
mod ui;

use idevice::{
    IdeviceService, RsdService,
    amfi::AmfiClient,
    core_device_proxy::CoreDeviceProxy,
    cryptexd::{
        CryptexInstallRequest, CryptexdClient, FEATURE_CRYPTEX_INSTALL, InstalledCryptex,
        assets::Cryptex1Assets, installed_ddi,
    },
    lockdown::LockdownClient,
    mobile_image_mounter::ImageMounter,
    provider::{IdeviceProvider, UsbmuxdProvider},
    rsd::RsdHandshake,
    tcp::handle::AdapterHandle,
    usbmuxd::{Connection, UsbmuxdAddr, UsbmuxdDevice},
};
use image::{Image, Kind};
use plist::{Dictionary, Value};
use sha2::{Digest, Sha384};
use std::{io::Write, path::PathBuf};
use ui::{Stop, Ui};

type Res<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;
type Client = CryptexdClient<Box<dyn idevice::ReadWrite>>;

const LABEL: &str = "e18-b1";
const CRYPTEXD: &str = "com.apple.security.cryptexd.remote";
const TESTMANAGERD: &str = "com.apple.dt.testmanagerd.remote";

const HELP: &str = "\
e18-b1 [--phone N] <command>

  info                 read model, iOS version and Developer Mode. Changes nothing.
  image                say if a developer image is mounted and which kind the phone wants. Changes nothing.
  mount <folder>       mount the developer image in <folder> (the one with BuildManifest.plist).
  services             open the tunnel, list the services, look for testmanagerd. Changes nothing.
  unmount              take the developer image off again.
  show-developer-mode  make the Developer Mode switch appear in Settings. It does not turn it on.
";

pub struct Ctx {
    pub socket: PathBuf,
    /// Only the tests set this, to send the signing request to a local fake of Apple's server.
    /// The command line cannot reach it.
    pub curl_test_args: Vec<String>,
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
    let done = match args[..] {
        ["info"] => info(&mut ui, ctx, number).await,
        ["image"] => image_state(&mut ui, ctx, number).await,
        ["mount", dir] => mount(&mut ui, ctx, number, dir.into()).await,
        ["services"] => services(&mut ui, ctx, number).await,
        ["unmount"] => unmount(&mut ui, ctx, number).await,
        ["show-developer-mode"] => show_developer_mode(&mut ui, ctx, number).await,
        _ => {
            HELP.lines().for_each(|l| ui.line(l));
            Err(Stop)
        }
    };
    done.is_ok()
}

async fn info(ui: &mut Ui<'_>, ctx: &Ctx, number: Option<u32>) -> Result<(), Stop> {
    let phone = open(ui, ctx, number).await?;
    developer_mode(ui, &phone).await
}

async fn show_developer_mode(ui: &mut Ui<'_>, ctx: &Ctx, number: Option<u32>) -> Result<(), Stop> {
    let phone = open(ui, ctx, number).await?;
    ui.step("ask the phone to show the Developer Mode switch", async {
        let mut amfi = AmfiClient::connect(&phone.provider).await?;
        Ok(amfi.reveal_developer_mode_option_in_ui().await?)
    })
    .await?;
    ui.pass("the switch is in Settings > Privacy & Security > Developer Mode, still as it was");
    Ok(())
}

async fn image_state(ui: &mut Ui<'_>, ctx: &Ctx, number: Option<u32>) -> Result<(), Stop> {
    let phone = open(ui, ctx, number).await?;
    let mut tunnel = open_tunnel(ui, &phone).await?;
    let on_phone = mounted(ui, &phone, &mut tunnel).await?;
    match &on_phone[..] {
        [] => ui.pass("no developer image is mounted"),
        some => some.iter().for_each(|m| ui.pass(&m.describe())),
    }
    wanted(ui, &phone, &tunnel).await?;
    Ok(())
}

async fn services(ui: &mut Ui<'_>, ctx: &Ctx, number: Option<u32>) -> Result<(), Stop> {
    let phone = open(ui, ctx, number).await?;
    let tunnel = open_tunnel(ui, &phone).await?;
    let mut names: Vec<&String> = tunnel.rsd.services.keys().collect();
    names.sort();
    names.iter().for_each(|n| ui.line(&format!("      {n}")));
    ui.pass(&format!("{} services", names.len()));
    if !tunnel.rsd.services.contains_key(TESTMANAGERD) {
        ui.fail(&format!(
            "{TESTMANAGERD} is not there. It comes with the developer image: run `image`."
        ));
        return Err(Stop);
    }
    ui.pass(&format!("{TESTMANAGERD} is there"));
    Ok(())
}

async fn mount(ui: &mut Ui<'_>, ctx: &Ctx, number: Option<u32>, dir: PathBuf) -> Result<(), Stop> {
    let phone = open(ui, ctx, number).await?;
    developer_mode(ui, &phone).await?;
    let mut tunnel = open_tunnel(ui, &phone).await?;
    if let Some(m) = mounted(ui, &phone, &mut tunnel).await?.first() {
        ui.pass(&format!("{}. Nothing sent, nothing changed", m.describe()));
        return Ok(());
    }
    let (wants, ids) = wanted(ui, &phone, &tunnel).await?;

    let image = ui
        .step("read the image folder", async {
            image::load(&dir, wants, tunnel.takes_cryptex(), &ids)
        })
        .await?;
    for (name, sha256) in &image.hashes {
        ui.line(&format!("      SHA-256 {sha256}  {name}"));
    }
    ui.pass(&format!(
        "the folder has a {:?} image for this phone",
        image.kind
    ));
    if image.kind != wants {
        ui.line(&format!(
            "NOTE  the phone wants {wants:?}. The folder does not have it, so the phone may refuse."
        ));
    }

    match image.kind {
        Kind::Personalized => mount_personalized(ui, ctx, &phone, &image, &ids).await?,
        Kind::Cryptex => mount_cryptex(ui, ctx, &mut tunnel, image).await?,
    }

    match mounted(ui, &phone, &mut tunnel).await?.first() {
        Some(m) => ui.pass(&format!("asked the phone again: {}", m.describe())),
        None => {
            ui.fail("the phone took the image but does not list it as mounted");
            return Err(Stop);
        }
    }
    Ok(())
}

async fn unmount(ui: &mut Ui<'_>, ctx: &Ctx, number: Option<u32>) -> Result<(), Stop> {
    let phone = open(ui, ctx, number).await?;
    let mut tunnel = open_tunnel(ui, &phone).await?;
    let on_phone = mounted(ui, &phone, &mut tunnel).await?;
    if on_phone.is_empty() {
        ui.pass("no developer image is mounted, nothing to undo");
        return Ok(());
    }
    let result = unmount_all(ui, &phone, &mut tunnel, &on_phone).await;
    if result.is_err() {
        ui.line(
            "NOTE  other way: restart the iPhone, then run `image` to check. That a restart takes \
             the image off is what tool makers report; it is not tested here.",
        );
    }
    result
}

async fn unmount_all(
    ui: &mut Ui<'_>,
    phone: &Phone,
    tunnel: &mut Tunnel,
    on_phone: &[Mounted],
) -> Result<(), Stop> {
    for m in on_phone {
        ui.step("unmount", async {
            match m {
                Mounted::Mounter { path, .. } => {
                    let mut mounter = ImageMounter::connect(&phone.provider).await?;
                    mounter.unmount_image(path.as_str()).await?;
                }
                Mounted::Cryptex(c) => {
                    let client = tunnel.cryptexd().await?;
                    client.uninstall(&c.identifier, Some(&c.version)).await?;
                }
            }
            Ok(())
        })
        .await?;
    }
    if !mounted(ui, phone, tunnel).await?.is_empty() {
        ui.fail("the phone said yes but still lists the image as mounted");
        return Err(Stop);
    }
    ui.pass("asked the phone again: no developer image is mounted");
    Ok(())
}

struct Phone {
    provider: UsbmuxdProvider,
    ecid: u64,
}

/// Picks the one phone, reads what must stay out of the output, then its model and iOS version.
async fn open(ui: &mut Ui<'_>, ctx: &Ctx, number: Option<u32>) -> Result<Phone, Stop> {
    let addr = UsbmuxdAddr::UnixSocket(ctx.socket.to_string_lossy().into_owned());
    let mut phones = ui
        .step("ask this Mac for connected phones", async {
            Ok(addr.connect(1).await?.get_devices().await?)
        })
        .await?;
    phones.iter().for_each(|p| ui.hide(&p.udid));
    phones.retain(|p| p.connection_type == Connection::Usb);
    if let Some(n) = number {
        phones.retain(|p| p.device_id == n);
    }
    let device = match &phones[..] {
        [one] => one,
        [] => {
            ui.fail("no such iPhone on USB");
            return Err(Stop);
        }
        many => {
            for p in many {
                let what = short_facts(&addr, p).await;
                ui.line(&format!("      --phone {}  {what}", p.device_id));
            }
            ui.fail("more than one iPhone: unplug the others or choose one with --phone");
            return Err(Stop);
        }
    };
    let provider = device.to_provider(addr, LABEL);
    let facts = ui
        .step("open a session with the phone", async {
            let mut lockdown = LockdownClient::connect(&provider).await?;
            lockdown
                .start_session(&provider.get_pairing_file().await?)
                .await?;
            let mut facts = Vec::new();
            for key in [
                "UniqueDeviceID",
                "SerialNumber",
                "DeviceName",
                "UniqueChipID",
                "ProductType",
                "ProductVersion",
            ] {
                // Without these the output could not be kept clean, so a missing one stops here.
                let value = lockdown.get_value(Some(key), None).await;
                facts.push(value.map_err(|e| format!("{key}: {}", ui::chain(&e)))?);
            }
            Ok(facts)
        })
        .await?;
    let text = |i: usize| facts[i].as_string().unwrap_or_default();
    let ecid = facts[3].as_unsigned_integer().unwrap_or_default();
    if ecid == 0 || (0..3).any(|i| text(i).is_empty()) {
        ui.fail(
            "the phone's own numbers are not readable, so they cannot be kept out of the output",
        );
        return Err(Stop);
    }
    (0..3).for_each(|i| ui.hide(text(i)));
    ui.hide(&ecid.to_string());
    ui.hide(&format!("{ecid:x}"));
    ui.pass(&format!("phone: {}, iOS {}", text(4), text(5)));
    Ok(Phone { provider, ecid })
}

/// Model and iOS version for the choice between phones. Never the name.
async fn short_facts(addr: &UsbmuxdAddr, phone: &UsbmuxdDevice) -> String {
    let read = async {
        let provider = phone.to_provider(addr.clone(), LABEL);
        let mut lockdown = LockdownClient::connect(&provider).await.ok()?;
        let model = lockdown.get_value(Some("ProductType"), None).await.ok()?;
        let ios = lockdown
            .get_value(Some("ProductVersion"), None)
            .await
            .ok()?;
        Some(format!("{}, iOS {}", model.as_string()?, ios.as_string()?))
    };
    let read = tokio::time::timeout(std::time::Duration::from_secs(5), read).await;
    read.ok().flatten().unwrap_or("model not readable".into())
}

async fn developer_mode(ui: &mut Ui<'_>, phone: &Phone) -> Result<(), Stop> {
    let on = ui
        .step("read Developer Mode", async {
            let mut mounter = ImageMounter::connect(&phone.provider).await?;
            Ok(mounter.query_developer_mode_status().await?)
        })
        .await?;
    if !on {
        ui.fail(
            "Developer Mode is off. Turn it on in Settings > Privacy & Security. \
             No switch there? `show-developer-mode` makes it appear.",
        );
        return Err(Stop);
    }
    ui.pass("Developer Mode is on");
    Ok(())
}

struct Tunnel {
    net: AdapterHandle,
    rsd: RsdHandshake,
}

impl Tunnel {
    async fn cryptexd(&mut self) -> Res<Client> {
        Ok(Client::connect_rsd(&mut self.net, &mut self.rsd).await?)
    }

    fn takes_cryptex(&self) -> bool {
        let features = self
            .rsd
            .services
            .get(CRYPTEXD)
            .and_then(|s| s.features.as_ref());
        features.is_some_and(|f| f.iter().any(|f| f == FEATURE_CRYPTEX_INSTALL))
    }
}

/// The tunnel lives inside this process: no network interface on the Mac, so no sudo.
async fn open_tunnel(ui: &mut Ui<'_>, phone: &Phone) -> Result<Tunnel, Stop> {
    let tunnel = ui
        .step("open the tunnel", async {
            let proxy = CoreDeviceProxy::connect(&phone.provider).await?;
            let port = proxy.tunnel_info().server_rsd_port;
            let mut net = proxy.create_software_tunnel()?.to_async_handle();
            let rsd = RsdHandshake::new(net.connect(port).await?).await?;
            Ok(Tunnel { net, rsd })
        })
        .await?;
    ui.pass("the tunnel is open, without sudo");
    Ok(tunnel)
}

enum Mounted {
    Mounter { kind: String, path: String },
    Cryptex(InstalledCryptex),
}

impl Mounted {
    fn describe(&self) -> String {
        match self {
            Self::Mounter { kind, .. } => format!("a developer image is mounted, kind {kind}"),
            Self::Cryptex(c) => {
                format!(
                    "a developer image is mounted, kind Cryptex, version {}",
                    c.version
                )
            }
        }
    }
}

/// Asks both places where a developer image can be.
async fn mounted(
    ui: &mut Ui<'_>,
    phone: &Phone,
    tunnel: &mut Tunnel,
) -> Result<Vec<Mounted>, Stop> {
    ui.step("ask which images are mounted", async {
        let mut found = Vec::new();
        if tunnel.rsd.services.contains_key(CRYPTEXD) {
            let ddi = installed_ddi(&mut tunnel.net, &mut tunnel.rsd).await?;
            found.extend(ddi.map(Mounted::Cryptex));
        }
        let mut mounter = ImageMounter::connect(&phone.provider).await?;
        for entry in mounter.copy_devices().await? {
            let Some(entry) = entry.as_dictionary() else {
                continue;
            };
            let text = |key: &str| {
                entry
                    .get(key)
                    .and_then(Value::as_string)
                    .unwrap_or_default()
            };
            let path = text("MountPath");
            let off = entry.get("IsMounted").and_then(Value::as_boolean) == Some(false);
            // Newer phones use /System/Developer, iOS 16 and older /Developer.
            if !off && ["/System/Developer", "/Developer"].contains(&path) {
                found.push(Mounted::Mounter {
                    kind: text("DiskImageType").into(),
                    path: path.into(),
                });
            }
        }
        // One Cryptex image can show up in both lists. Undo it where it was installed.
        if found.len() > 1 {
            found.retain(|m| matches!(m, Mounted::Cryptex(_)));
        }
        Ok(found)
    })
    .await
}

/// Which kind the phone wants, and the chip facts that choose the right image.
async fn wanted(
    ui: &mut Ui<'_>,
    phone: &Phone,
    tunnel: &Tunnel,
) -> Result<(Kind, Dictionary), Stop> {
    let ids = ui
        .step("ask which image kind the phone wants", async {
            let mut mounter = ImageMounter::connect(&phone.provider).await?;
            Ok(mounter.query_personalization_identifiers(None).await?)
        })
        .await?;
    let kind = match tunnel.takes_cryptex() {
        true => Kind::Cryptex,
        false => Kind::Personalized,
    };
    ui.pass(&format!("the phone wants a {kind:?} image"));
    Ok((kind, ids))
}

async fn mount_personalized(
    ui: &mut Ui<'_>,
    ctx: &Ctx,
    phone: &Phone,
    image: &Image,
    ids: &Dictionary,
) -> Result<(), Stop> {
    const TYPE: &str = "DeveloperDiskImage";
    let [dmg, trust_cache] = &image.files[..] else {
        unreachable!("a Personalized image has two files");
    };
    let saved = ui
        .step("look for a signature the phone already has", async {
            let mut mounter = ImageMounter::connect(&phone.provider).await?;
            let hash = Sha384::digest(dmg).to_vec();
            Ok(mounter.query_personalization_manifest(TYPE, hash).await)
        })
        .await?;
    let signature = match saved {
        Ok(signature) => {
            ui.pass("the phone already has a signature for this image. Apple is not asked");
            signature
        }
        Err(e) => {
            ui.line(&format!(
                "NOTE  no saved signature on the phone ({})",
                ui::chain(&e)
            ));
            let nonce = ui
                .step("get a one-time number from the phone", async {
                    let mut mounter = ImageMounter::connect(&phone.provider).await?;
                    Ok(mounter.query_nonce(Some(TYPE)).await?)
                })
                .await?;
            let request = ui
                .step("write the signing request", async {
                    sign::personalized(image, ids, phone.ecid, nonce)
                })
                .await?;
            ask_apple(ui, ctx, &request).await?
        }
    };
    ui.step("send the image and mount it", async {
        let mut mounter = ImageMounter::connect(&phone.provider).await?;
        mounter
            .upload_image("Personalized", dmg, signature.clone())
            .await?;
        mounter
            .mount_image("Personalized", signature, Some(trust_cache.clone()), None)
            .await?;
        Ok(())
    })
    .await?;
    ui.pass("the phone took the image");
    Ok(())
}

async fn mount_cryptex(
    ui: &mut Ui<'_>,
    ctx: &Ctx,
    tunnel: &mut Tunnel,
    image: Image,
) -> Result<(), Stop> {
    let request = ui
        .step("write the signing request", async {
            let chip = tunnel.cryptexd().await?.read_personalization_identifiers();
            let chip = chip.await?;
            let domain = image.identity.get("Cryptex1,NonceDomain");
            let domain = domain.and_then(image::number);
            let domain = domain.ok_or("no Cryptex1,NonceDomain in BuildManifest.plist")?;
            let nonce = tunnel.cryptexd().await?.cryptex_nonce(domain).await?;
            sign::cryptex(&image, &chip, &nonce)
        })
        .await?;
    let signature = ask_apple(ui, ctx, &request).await?;
    ui.step("send the image and mount it", async {
        let mut files = image.files.into_iter();
        let mut next = || files.next().ok_or("a Cryptex image has four files");
        let (dmg, trust_cache, info, volume) = (next()?, next()?, next()?, next()?);
        let assets = Cryptex1Assets::from_parts(dmg, trust_cache, info, volume, image.identity);
        let properties = assets.cryptex1_properties()?;
        let request = CryptexInstallRequest::new(
            assets.image,
            assets.trustcache,
            signature,
            assets.info,
            assets.volumehash,
            properties,
        );
        Ok(tunnel.cryptexd().await?.install(request).await?)
    })
    .await?;
    ui.pass("the phone took the image");
    Ok(())
}

async fn ask_apple(ui: &mut Ui<'_>, ctx: &Ctx, request: &Dictionary) -> Result<Vec<u8>, Stop> {
    ui.line(&format!(
        "NOTE  Apple gets the phone's chip number, chip and board type and a one-time number: {}",
        sign::URL
    ));
    let ticket = ui
        .step("ask Apple to sign the image for this phone", async {
            sign::send(request, &ctx.curl_test_args).await
        })
        .await?;
    ui.pass("Apple signed the image for this phone");
    Ok(ticket)
}
