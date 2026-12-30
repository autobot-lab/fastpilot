//! The phone over USB: session, Developer Mode, tunnel and developer image.

use crate::{
    Ctx,
    image::{self, Image},
    ticket,
    ui::{self, Stop, Ui},
};
use idevice::{
    IdeviceService,
    amfi::AmfiClient,
    core_device_proxy::CoreDeviceProxy,
    cryptexd::{FEATURE_CRYPTEX_INSTALL, installed_ddi},
    lockdown::LockdownClient,
    mobile_image_mounter::ImageMounter,
    provider::{IdeviceProvider, UsbmuxdProvider},
    rsd::RsdHandshake,
    tcp::handle::AdapterHandle,
    usbmuxd::{Connection, UsbmuxdAddr, UsbmuxdDevice},
};
use plist::{Dictionary, Value};
use sha2::{Digest, Sha384};
use std::path::Path;

/// The one image kind this tool mounts.
const KIND: &str = "Personalized";
const LABEL: &str = "e18-b1";
const CRYPTEXD: &str = "com.apple.security.cryptexd.remote";
pub const TESTMANAGERD: &str = "com.apple.dt.testmanagerd.remote";

pub struct Phone {
    pub provider: UsbmuxdProvider,
    pub udid: String,
    ecid: u64,
}

/// Picks the one phone, reads what must stay out of the output, then its model and iOS version.
pub async fn open(ui: &mut Ui<'_>, ctx: &Ctx, number: Option<u32>) -> Result<Phone, Stop> {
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
    let udid = text(0).to_string();
    Ok(Phone {
        provider,
        udid,
        ecid,
    })
}

pub async fn show_developer_mode(ui: &mut Ui<'_>, phone: &Phone) -> Result<(), Stop> {
    ui.step("ask the phone to show the Developer Mode switch", async {
        let mut amfi = AmfiClient::connect(&phone.provider).await?;
        Ok(amfi.reveal_developer_mode_option_in_ui().await?)
    })
    .await?;
    ui.pass("the switch is in Settings > Privacy & Security > Developer Mode, still as it was");
    Ok(())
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

pub async fn developer_mode(ui: &mut Ui<'_>, phone: &Phone) -> Result<(), Stop> {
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

pub struct Tunnel {
    net: AdapterHandle,
    pub rsd: RsdHandshake,
}

impl Tunnel {
    pub fn takes_cryptex(&self) -> bool {
        let features = self
            .rsd
            .services
            .get(CRYPTEXD)
            .and_then(|s| s.features.as_ref());
        features.is_some_and(|f| f.iter().any(|f| f == FEATURE_CRYPTEX_INSTALL))
    }
}

/// The tunnel lives inside this process: no network interface on the Mac, so no sudo.
pub async fn open_tunnel(ui: &mut Ui<'_>, phone: &Phone) -> Result<Tunnel, Stop> {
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

/// A mounted developer image: its kind, and its path when it is a kind that `run` can mount.
pub struct Mounted {
    kind: String,
    path: Option<String>,
}

/// Asks both places where a developer image can be.
pub async fn mounted(
    ui: &mut Ui<'_>,
    phone: &Phone,
    tunnel: &mut Tunnel,
) -> Result<Option<Mounted>, Stop> {
    let found = ui
        .step("ask which images are mounted", async {
            let mut mounter = ImageMounter::connect(&phone.provider).await?;
            for entry in mounter.copy_devices().await? {
                let Some(entry) = entry.as_dictionary() else {
                    continue;
                };
                let text = |key: &str| {
                    let text = entry.get(key).and_then(Value::as_string);
                    text.unwrap_or_default()
                };
                let path = text("MountPath");
                let off = entry.get("IsMounted").and_then(Value::as_boolean) == Some(false);
                // Newer phones use /System/Developer, iOS 16 and older /Developer.
                if !off && ["/System/Developer", "/Developer"].contains(&path) {
                    let kind = text("DiskImageType").to_string();
                    let path = (kind == KIND).then(|| path.into());
                    return Ok(Some(Mounted { kind, path }));
                }
            }
            if tunnel.rsd.services.contains_key(CRYPTEXD) {
                let ddi = installed_ddi(&mut tunnel.net, &mut tunnel.rsd).await?;
                return Ok(ddi.map(|c| Mounted {
                    kind: format!("Cryptex {}", c.version),
                    path: None,
                }));
            }
            Ok(None)
        })
        .await?;
    match &found {
        Some(m) => ui.pass(&format!("a developer image is mounted, kind {}", m.kind)),
        None => ui.pass("no developer image is mounted"),
    }
    Ok(found)
}

/// Mounts the image in `dir`, which has BuildManifest.plist.
pub async fn mount(ui: &mut Ui<'_>, ctx: &Ctx, phone: &Phone, dir: &Path) -> Result<(), Stop> {
    let (image, ids) = ui
        .step("read this Mac's developer image", async {
            let mut mounter = ImageMounter::connect(&phone.provider).await?;
            let ids = mounter.query_personalization_identifiers(None).await?;
            Ok((image::load(dir, &ids)?, ids))
        })
        .await?;
    for (name, sha256) in &image.hashes {
        ui.line(&format!("      SHA-256 {sha256}  {name}"));
    }
    ui.pass("this Mac has a developer image for this phone");
    mount_personalized(ui, ctx, phone, &image, &ids).await
}

/// Takes the image off again, if the image mounter has it.
pub async fn unmount(ui: &mut Ui<'_>, phone: &Phone) -> Result<(), Stop> {
    let mut tunnel = open_tunnel(ui, phone).await?;
    let Some(m) = mounted(ui, phone, &mut tunnel).await? else {
        return Ok(());
    };
    let Some(path) = m.path else {
        ui.pass("this image is not the one `run` mounted, so it stays");
        return Ok(());
    };
    let done = ui.step("unmount the developer image", async {
        let mut mounter = ImageMounter::connect(&phone.provider).await?;
        Ok(mounter.unmount_image(path.as_str()).await?)
    });
    if done.await.is_err() || mounted(ui, phone, &mut tunnel).await?.is_some() {
        ui.line(
            "NOTE  other way: restart the iPhone. That a restart takes the image off is what tool \
             makers report; it is not tested here.",
        );
        return Err(Stop);
    }
    Ok(())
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
                    ticket::personalized(image, ids, phone.ecid, nonce)
                })
                .await?;
            ask_apple(ui, ctx, &request).await?
        }
    };
    ui.step("send the image and mount it", async {
        let mut mounter = ImageMounter::connect(&phone.provider).await?;
        mounter.upload_image(KIND, dmg, signature.clone()).await?;
        mounter
            .mount_image(KIND, signature, Some(trust_cache.clone()), None)
            .await?;
        Ok(())
    })
    .await?;
    ui.pass("the phone took the image");
    Ok(())
}

async fn ask_apple(ui: &mut Ui<'_>, ctx: &Ctx, request: &Dictionary) -> Result<Vec<u8>, Stop> {
    ui.line(&format!(
        "NOTE  Apple gets the phone's chip number, chip and board type and a one-time number: {}",
        ticket::URL
    ));
    let ticket = ui
        .step("ask Apple to sign the image for this phone", async {
            ticket::send(request, &ctx.curl_test_args).await
        })
        .await?;
    ui.pass("Apple signed the image for this phone");
    Ok(ticket)
}
