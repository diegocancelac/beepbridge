//! One phone connection: intro, pairing or session handshake, then the message loop
//! (SPEC §5.2, §5.3, §6.1, §6.4). All decisions are taken by the hub; this task owns the
//! socket and the Noise transport.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use bb_core::ident::{DeviceId, KEY_LEN, StaticKey};
use bb_core::intro::{Intro, Mode};
use bb_core::msg::{Decoded, PROTOCOL_VERSION, PcMsg, PhoneMsg, Version, error_code};
use bb_core::noise::{PeerInfo, Transport};
use bb_core::pairing::PcPairing;
use bb_core::rng::SharedRng;
use bb_core::session::PcSession;
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};

use crate::hub::{FromConn, ToConn};
use crate::net::FramedStream;
use crate::watch::{self, Watch};

/// Time allowed for the intro and the whole handshake.
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// A connection with no frame for this long is dead (SPEC §6.4).
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(15);

/// What a pairing attempt needs from the hub.
pub struct PairTicket {
    pub code: String,
    pub info: PeerInfo,
}

pub struct ConnCtx {
    pub id: u64,
    pub peer: SocketAddr,
    pub key: StaticKey,
    pub rng: SharedRng,
    pub hub: mpsc::UnboundedSender<FromConn>,
    pub watch: Arc<Watch>,
}

async fn ask<T>(
    hub: &mpsc::UnboundedSender<FromConn>,
    make: impl FnOnce(oneshot::Sender<T>) -> FromConn,
) -> Option<T> {
    let (tx, rx) = oneshot::channel();
    hub.send(make(tx)).ok()?;
    rx.await.ok()
}

/// Whether this connection holds the pairing slot, and whether it already sent a frame.
/// It lives outside the handshake future so a timeout, which drops that future, still
/// leaves the hub able to be told the slot is free.
#[derive(Default)]
struct PairSlot(AtomicU8);

impl PairSlot {
    const FREE: u8 = 0;
    const HELD: u8 = 1;
    const ATTEMPTED: u8 = 2;

    fn hold(&self) {
        self.0.store(Self::HELD, Ordering::Relaxed);
    }

    fn attempt(&self) {
        self.0.store(Self::ATTEMPTED, Ordering::Relaxed);
    }

    fn release(&self) {
        self.0.store(Self::FREE, Ordering::Relaxed);
    }

    /// `Some(attempted)` while the slot is held.
    fn held(&self) -> Option<bool> {
        match self.0.load(Ordering::Relaxed) {
            Self::FREE => None,
            state => Some(state == Self::ATTEMPTED),
        }
    }
}

pub async fn handle(stream: TcpStream, ctx: ConnCtx) {
    let mut io = FramedStream::new(stream);
    let slot = PairSlot::default();
    let result = tokio::time::timeout(HANDSHAKE_TIMEOUT, handshake(&mut io, &ctx, &slot)).await;
    let (transport, device, public) = match result {
        Ok(Some(t)) => t,
        Ok(None) => {
            io.shutdown().await;
            return;
        }
        Err(_) => {
            tracing::debug!("conn {}: handshake timed out", ctx.id);
            if let Some(attempted) = slot.held() {
                // Same as a closed connection: the window must not stay locked, and a
                // client that sent frames and then stalled still used up an attempt.
                let _ = ask(&ctx.hub, |reply| FromConn::PairDone {
                    conn: ctx.id,
                    attempted,
                    result: None,
                    reply,
                })
                .await;
            }
            io.shutdown().await;
            return;
        }
    };
    session(io, transport, device, public, &ctx).await;
}

async fn handshake(
    io: &mut FramedStream,
    ctx: &ConnCtx,
    slot: &PairSlot,
) -> Option<(Transport, DeviceId, [u8; KEY_LEN])> {
    let intro = Intro::decode(&io.read().await.ok()??).ok()?;
    match intro.mode {
        Mode::Pair => pair(io, ctx, slot).await,
        Mode::Session => {
            let msg1 = io.read().await.ok()??;
            let s = PcSession::read_hello(&ctx.key, &msg1, &ctx.rng).ok()?;
            let public = *s.phone_public();
            let paired = ask(&ctx.hub, |reply| FromConn::IsPaired { public, reply }).await?;
            let (msg2, mut t) = s.accept().ok()?;
            io.write(&msg2).await.ok()?;
            if !paired {
                // Tell the phone why, so it can offer to pair again.
                let err = PcMsg::Error {
                    code: error_code::NOT_PAIRED.into(),
                    msg: "this phone is not paired with this PC".into(),
                };
                if let Ok(c) = t.encrypt(&err.encode()) {
                    let _ = io.write(&c).await;
                }
                return None;
            }
            Some((t, DeviceId::of(&public), public))
        }
    }
}

async fn pair(
    io: &mut FramedStream,
    ctx: &ConnCtx,
    slot: &PairSlot,
) -> Option<(Transport, DeviceId, [u8; KEY_LEN])> {
    let ticket: PairTicket = ask(&ctx.hub, |reply| FromConn::PairStart {
        conn: ctx.id,
        reply,
    })
    .await??;
    slot.hold();
    let mut p = PcPairing::new(&ticket.code, &ctx.key, ticket.info, &ctx.rng);
    let mut attempted = false;
    let outcome = loop {
        let frame = match io.read().await {
            Ok(Some(f)) => f,
            _ => break None,
        };
        attempted = true;
        slot.attempt();
        match p.read(&frame) {
            Ok(step) => {
                if let Some(out) = step.send
                    && io.write(&out).await.is_err()
                {
                    break None;
                }
                if let Some(done) = step.done {
                    break Some(done);
                }
            }
            Err(e) => {
                tracing::info!("conn {}: pairing failed: {e}", ctx.id);
                break None;
            }
        }
    };
    // From here on the PairDone below is what frees the slot; it is sent right away,
    // before any await point, so a timeout cannot cancel it half way.
    slot.release();
    match outcome {
        Some(done) => {
            let ok = ask(&ctx.hub, |reply| FromConn::PairDone {
                conn: ctx.id,
                attempted,
                result: Some((done.peer_public, done.peer_info.clone())),
                reply,
            })
            .await?;
            ok.then_some((done.transport, done.peer_id, done.peer_public))
        }
        None => {
            let _ = ask(&ctx.hub, |reply| FromConn::PairDone {
                conn: ctx.id,
                attempted,
                result: None,
                reply,
            })
            .await;
            None
        }
    }
}

async fn session(
    mut io: FramedStream,
    mut t: Transport,
    device: DeviceId,
    public: [u8; KEY_LEN],
    ctx: &ConnCtx,
) {
    let (tx, mut rx) = mpsc::unbounded_channel::<ToConn>();
    if ctx
        .hub
        .send(FromConn::Attach {
            conn: ctx.id,
            device,
            public,
            tx,
            jumps: ctx.watch.jumps(),
        })
        .is_err()
    {
        return;
    }
    let mut peer_v: Option<Version> = None;
    let close_with = |code: &str, msg: &str| PcMsg::Error {
        code: code.into(),
        msg: msg.into(),
    };
    let mut final_msg: Option<PcMsg> = None;
    // On the wall clock: the timeout below is on one that may stand still while the PC
    // sleeps, and gives a frame that is there before it gives up.
    let mut last_frame = (ctx.watch.clock)();
    loop {
        let timeout = if peer_v.is_some() {
            IDLE_TIMEOUT
        } else {
            HANDSHAKE_TIMEOUT
        };
        tokio::select! {
            frame = tokio::time::timeout(timeout, io.read()) => {
                let frame = match frame {
                    Ok(Ok(Some(f))) => f,
                    Ok(Ok(None)) | Ok(Err(_)) => break,
                    Err(_) => {
                        tracing::debug!("conn {}: idle timeout", ctx.id);
                        break;
                    }
                };
                let now = (ctx.watch.clock)();
                if watch::jumped(last_frame, now) {
                    // Not processed: the phone connects again and `sync` says what the PC has.
                    tracing::info!("conn {}: dropping what was held across a clock jump", ctx.id);
                    break;
                }
                last_frame = now;
                let Ok(plain) = t.decrypt(&frame) else {
                    tracing::info!("conn {}: decryption failed", ctx.id);
                    break;
                };
                let msg = match PhoneMsg::decode(&plain, peer_v) {
                    Ok(Decoded::Msg(m)) => m,
                    Ok(Decoded::Ignored) => {
                        tracing::debug!("conn {}: ignoring a message of unknown type", ctx.id);
                        continue;
                    }
                    Err(e) => {
                        tracing::info!("conn {}: bad message: {e}", ctx.id);
                        final_msg = Some(close_with(error_code::PROTOCOL, &e.to_string()));
                        break;
                    }
                };
                match &msg {
                    PhoneMsg::Hello(h) => {
                        if h.v.major != PROTOCOL_VERSION.major {
                            final_msg = Some(close_with(
                                error_code::VERSION,
                                &format!("protocol {}.x is not supported; this PC speaks {}.{}",
                                    h.v.major, PROTOCOL_VERSION.major, PROTOCOL_VERSION.minor),
                            ));
                            break;
                        }
                        peer_v = Some(h.v);
                    }
                    PhoneMsg::Ping { n } => {
                        let pong = PcMsg::Pong { n: *n }.encode();
                        match t.encrypt(&pong) {
                            Ok(c) if io.write(&c).await.is_ok() => continue,
                            _ => break,
                        }
                    }
                    _ if peer_v.is_none() => {
                        final_msg = Some(close_with(error_code::PROTOCOL, "hello expected first"));
                        break;
                    }
                    _ => {}
                }
                if ctx.hub.send(FromConn::Msg { conn: ctx.id, device, msg }).is_err() {
                    break;
                }
            }
            out = rx.recv() => {
                match out {
                    Some(ToConn::Send(m)) => {
                        match t.encrypt(&m.encode()) {
                            Ok(c) if io.write(&c).await.is_ok() => {}
                            _ => break,
                        }
                    }
                    Some(ToConn::Close(m)) => {
                        final_msg = m;
                        break;
                    }
                    None => break,
                }
            }
        }
    }
    if let Some(m) = final_msg
        && let Ok(c) = t.encrypt(&m.encode())
    {
        let _ = io.write(&c).await;
    }
    io.shutdown().await;
    let _ = ctx.hub.send(FromConn::Detach {
        conn: ctx.id,
        device,
    });
}
