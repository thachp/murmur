use crate::pieces::{cut, Joiner};
use ble_peripheral_rust::{gatt::{characteristic::Characteristic as Slot, peripheral_event::*, properties::{AttributePermission as Allow, CharacteristicProperty as Can}, service::Service},
    Peripheral as Beacon, PeripheralImpl};
use btleplug::{api::{Central, CentralState, Manager as _, Peripheral as _, ScanFilter, WriteType}, platform::{Adapter, Manager, Peripheral}};
use futures::StreamExt;
use sha2::{Digest, Sha256};
use std::{collections::HashMap, error::Error, sync::{Arc, Mutex}, time::{Duration, Instant}};
use tokio::{sync::mpsc, time::{sleep, timeout}};
use uuid::Uuid;

type Res<T> = Result<T, Box<dyn Error + Send + Sync>>;
const SERVICE: Uuid = Uuid::from_u128(0x6d75726d_7572_4254_8e57_000000000001);
const INBOX: Uuid = Uuid::from_u128(0x6d75726d_7572_4254_8e57_000000000002);
const OUTBOX: Uuid = Uuid::from_u128(0x6d75726d_7572_4254_8e57_000000000003);
/// What one sealed Crowdhum message weighs for up to 16 readers.
const MURMUR_SIZE: usize = 3131;
/// Every Bluetooth LE device can carry pieces this small.
const SMALLEST: usize = 20;
const RUN_FOR: Duration = Duration::from_secs(120);

#[cfg(target_os = "macos")]
const ME: &str = "Mac";
#[cfg(target_os = "windows")]
const ME: &str = "Windows";

#[derive(Default, Clone)]
struct Score { visible: Option<String>, heard: Option<String>, found: Option<String>, short: Option<String>, long: Option<String> }
type Board = Arc<Mutex<Score>>;

fn say(m: impl AsRef<str>) { println!("  {}", m.as_ref()); }
fn digest(b: &[u8]) -> Vec<u8> { Sha256::digest(b)[..8].to_vec() }

/// Be found: announce ourselves, and answer whatever arrives.
async fn be_found(board: Board) -> Res<()> {
    let (tx, mut rx) = mpsc::channel(256);
    let mut b = Beacon::new(tx).await?;
    let t = Instant::now();
    while !b.is_powered().await.unwrap_or(false) {
        if t.elapsed() > Duration::from_secs(20) { return Err("Bluetooth is off, or this app isn't allowed to use it".into()); }
        sleep(Duration::from_millis(500)).await;
    }
    b.add_service(&Service { uuid: SERVICE, primary: true, characteristics: vec![
        // Writes are always acknowledged; the Windows library crashes on the other kind.
        Slot { uuid: INBOX, properties: vec![Can::Write], permissions: vec![Allow::Writeable], ..Default::default() },
        Slot { uuid: OUTBOX, properties: vec![Can::Notify], permissions: vec![Allow::Readable], ..Default::default() },
    ] }).await?;
    b.start_advertising("bt-test", &[SERVICE]).await?;
    sleep(Duration::from_secs(1)).await;
    if !b.is_advertising().await? { return Err("the Bluetooth chip refused to announce itself; some can't".into()); }
    say("[be found] announcing. Waiting for the other computer to find us...");
    board.lock().unwrap().visible = Some("announcing".into());

    let mut joiners: HashMap<String, Joiner> = HashMap::new();
    let mut replies = 0u8;
    while let Some(ev) = rx.recv().await {
        match ev {
            PeripheralEvent::StateUpdate { is_powered: false } => say("[be found] Bluetooth was switched off"),
            PeripheralEvent::CharacteristicSubscriptionUpdate { subscribed: true, .. } => say("[be found] the other computer connected to us"),
            PeripheralEvent::CharacteristicSubscriptionUpdate { subscribed: false, .. } => say("[be found] the other computer disconnected"),
            PeripheralEvent::ReadRequest { responder, .. } => { let _ = responder.send(ReadRequestResponse { value: vec![], response: RequestResponse::RequestNotSupported }); }
            PeripheralEvent::WriteRequest { request, value, responder, .. } => {
                let _ = responder.send(WriteRequestResponse { response: RequestResponse::Success });
                if joiners.len() > 32 { joiners.clear(); }
                let Some(msg) = joiners.entry(request.client).or_default().add(&value) else { continue };
                let answer = match msg.split_first() {
                    Some((b'H', who)) => {
                        let who: String = String::from_utf8_lossy(who).chars().filter(|c| c.is_alphanumeric()).take(20).collect();
                        say(format!("[be found] got hello from {who}"));
                        board.lock().unwrap().heard = Some(format!("hello from {who}"));
                        [b"h", ME.as_bytes()].concat()
                    }
                    Some((b'B', _)) => {
                        say(format!("[be found] got a full-size message, {} bytes", msg.len()));
                        board.lock().unwrap().heard = Some(format!("a full-size message, {} bytes", msg.len()));
                        [b"b", &digest(&msg)[..]].concat()
                    }
                    _ => continue,
                };
                replies = replies.wrapping_add(1);
                for p in cut(replies, &answer, SMALLEST) {
                    if let Err(e) = b.update_characteristic(OUTBOX, p).await { say(format!("[be found] couldn't answer: {e}")); }
                    sleep(Duration::from_millis(15)).await;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Find: look for the other computer, connect, and try messages.
async fn find(board: Board) -> Res<()> {
    let manager = Manager::new().await?;
    let radio = manager.adapters().await?.into_iter().next().ok_or("no Bluetooth found on this computer")?;
    let t = Instant::now();
    while radio.adapter_state().await? != CentralState::PoweredOn {
        if t.elapsed() > Duration::from_secs(20) { return Err("Bluetooth is off, or this app isn't allowed to use it".into()); }
        sleep(Duration::from_millis(500)).await;
    }
    loop {
        // Uneven waits, so both computers don't keep dialling at the same moment.
        sleep(Duration::from_millis(rand::random::<u64>() % 4000)).await;
        let other = look(&radio).await?;
        let r = other.properties().await?.and_then(|p| p.rssi).map_or("unknown".into(), |r| format!("{r} dBm"));
        say(format!("[find] found the other computer, signal {r}. Connecting..."));
        board.lock().unwrap().found.get_or_insert(format!("signal {r}"));
        let result = match timeout(Duration::from_secs(40), talk(&other, &board)).await { Ok(r) => r, Err(_) => Err("took too long".into()) };
        let _ = timeout(Duration::from_secs(5), other.disconnect()).await;
        match result {
            Ok(()) => return Ok(()),
            Err(e) => say(format!("[find] that attempt failed: {e}. Trying again...")),
        }
    }
}

async fn look(radio: &Adapter) -> Res<Peripheral> {
    say("[find] looking for the other computer...");
    radio.start_scan(ScanFilter { services: vec![SERVICE] }).await?;
    loop {
        for p in radio.peripherals().await? {
            // Not every system applies the filter, so check again.
            if p.properties().await?.map_or(false, |x| x.services.contains(&SERVICE)) {
                radio.stop_scan().await?;
                return Ok(p);
            }
        }
        sleep(Duration::from_millis(500)).await;
    }
}

async fn talk(p: &Peripheral, board: &Board) -> Res<()> {
    p.connect().await?;
    p.discover_services().await?;
    let slots = p.characteristics();
    let slot = |u: Uuid| slots.iter().find(|c| c.uuid == u).cloned().ok_or("connected, but the test service wasn't there");
    let (inbox, outbox) = (slot(INBOX)?, slot(OUTBOX)?);
    let mut heard = p.notifications().await?;
    p.subscribe(&outbox).await?;
    sleep(Duration::from_millis(500)).await;
    // 3 bytes of each packet are Bluetooth's own; stay a little under common limits.
    let size = (p.mtu() as usize).saturating_sub(3).clamp(SMALLEST, 244);
    let mut joiner = Joiner::default();

    let mut ask = async |number: u8, msg: &[u8], size: usize| -> Res<Vec<u8>> {
        for piece in cut(number, msg, size) { p.write(&inbox, &piece, WriteType::WithResponse).await?; }
        timeout(Duration::from_secs(10), async {
            while let Some(n) = heard.next().await {
                if n.uuid == OUTBOX { if let Some(m) = joiner.add(&n.value) { return Ok(m); } }
            }
            Err("the connection dropped".into())
        }).await.map_err(|_| "sent, but no answer came back")?
    };

    let t = Instant::now();
    let r = ask(1, &[b"H", ME.as_bytes()].concat(), SMALLEST).await?;
    if r.first() != Some(&b'h') { return Err("got a garbled answer to hello".into()); }
    let s = format!("{} ms there and back", t.elapsed().as_millis());
    say(format!("[find] short message worked: {s}"));
    board.lock().unwrap().short = Some(s);

    let mut big: Vec<u8> = (0..MURMUR_SIZE).map(|_| rand::random()).collect();
    big[0] = b'B';
    let t = Instant::now();
    let r = ask(2, &big, size).await?;
    if r != [b"b", &digest(&big)[..]].concat() { return Err("the full-size message arrived damaged".into()); }
    let secs = t.elapsed().as_secs_f64();
    let s = format!("{MURMUR_SIZE} bytes in {secs:.1} s, in pieces of {size}");
    say(format!("[find] full-size message worked: {s}"));
    board.lock().unwrap().long = Some(s);
    Ok(())
}

fn report(s: &Score) {
    let line = |name: &str, v: &Option<String>| println!("{} {name}{}", if v.is_some() { "YES" } else { "NO " }, v.as_ref().map_or(String::new(), |v| format!(" ({v})")));
    println!("\n===== RESULT on {ME} - copy this into the chat =====");
    line("Can announce itself", &s.visible);
    line("The other computer reached us", &s.heard);
    line("Found the other computer", &s.found);
    line("Short message there and back", &s.short);
    line("Full-size Crowdhum message there and back", &s.long);
    println!("====================================================");
}

#[tokio::main]
pub async fn main() {
    println!("Bluetooth test on {ME}. Run it on both computers, a few feet apart.");
    println!("This test is not hidden or encrypted; it only sends test data. Takes up to {} minutes.", RUN_FOR.as_secs() / 60);
    if ME == "Mac" { println!("If the Mac asks to let your terminal use Bluetooth, allow it, then run this again."); }
    println!();
    let board = Board::default();
    let (a, b) = (board.clone(), board.clone());
    let mut tasks = vec![];
    tasks.push(tokio::spawn(async move { if let Err(e) = be_found(a).await { say(format!("[be found] PROBLEM: {e}")); } }));
    tasks.push(tokio::spawn(async move { match find(b).await { Ok(()) => say("[find] done."), Err(e) => say(format!("[find] PROBLEM: {e}")) } }));
    let start = Instant::now();
    let mut done_at = None;
    while start.elapsed() < RUN_FOR {
        sleep(Duration::from_millis(500)).await;
        let s = board.lock().unwrap().clone();
        if s.long.is_some() && s.heard.as_ref().map_or(false, |h| h.contains("full-size")) {
            // Both ways worked. Stay a little longer so the other side can finish too.
            if done_at.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(5) { break; }
        }
        if tasks.iter().all(|t| t.is_finished()) { break; }
    }
    report(&board.lock().unwrap());
    std::process::exit(0)
}
