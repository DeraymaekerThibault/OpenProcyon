//! The connections of a network peer (#750 O): one TCP stream per other machine, each with a reader thread that turns lines into
//! events and a writer thread that sends what the game queues, so the game never waits on the network. The host also has a listening
//! thread. What the messages mean is the session's (`NetPeer`, `net.rs`); this module only moves them.
//!
//! Limits (#369 section 7, #750 N and O): a line of at most `MAX_LINE` (`read_message`), at most `MAX_PENDING` messages a link has
//! sent and the game has not taken in, at most `MAX_QUEUED` waiting to be written, a `ping` from an idle writer every `PING_EVERY`,
//! a link silent (or whose write is stuck) for `SILENT_FOR` ends, at most `MAX_LINKS` connections on a host. PROVISIONAL: the numbers.
use super::{Msg, encode, read_message};
use crate::commands::PlayerId;
use bevy::log::{error, info, warn};
use std::io::{BufReader, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, TrySendError, channel, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Most messages of one link that the game has not taken in yet (#369 section 7): the reader thread drops a link over it, so a flood
/// cannot use up memory, also before the battle has loaded (the host takes messages in only then). PROVISIONAL: an honest link has
/// a few turns per player waiting (`lockstep::MAX_AHEAD`).
pub(super) const MAX_PENDING: usize = 1024;
/// A link with nothing else to send sends `ping` this often, from its writer thread, whatever the game is doing (loading, a frozen
/// frame), so the other side can tell a quiet machine from a gone one (#750 N).
pub(super) const PING_EVERY: Duration = if cfg!(test) { Duration::from_millis(200) } else { Duration::from_secs(5) };
/// A link that has sent nothing for this long, not even a ping, is gone (a machine that lost its network or power without closing the
/// connection): it ends like a closed one. PROVISIONAL.
pub(super) const SILENT_FOR: Duration = if cfg!(test) { Duration::from_secs(2) } else { Duration::from_secs(30) };
/// Most messages waiting for one link's writer thread. The game never waits for a write (#750 N: a machine that stopped reading would
/// freeze the host, and through it everyone); a link over it, or whose write is stuck for `SILENT_FOR`, ends. PROVISIONAL.
pub(super) const MAX_QUEUED: usize = 1024;
/// Most connections a host keeps at once: eight seats and as many machines on their way in (#750 O: each connection costs two
/// threads, so a flood of connections could use them up). PROVISIONAL.
pub(super) const MAX_LINKS: usize = 16;

/// What the reader threads and the host's listener tell the game.
pub(super) enum Event {
    /// A stream: a machine that connected to the host, or the host this machine reached.
    Connected(TcpStream),
    Message(usize, Msg),
    Closed(usize, String),
    /// A joining machine could not reach the host (`NetPeer::join`, the tests of the match).
    #[cfg(test)]
    Unreachable(String),
}

/// One stream to another machine, and what the session knows of it.
pub(super) struct Link {
    pub id: usize,
    /// To its writer thread (`writer`): dropping it lets the thread send what is queued, then close the stream.
    out: SyncSender<Vec<u8>>,
    /// The writer thread has sent everything and closed the stream (`Transport::flush` waits for it a moment).
    flushed: Arc<AtomicBool>,
    /// Its messages the reader thread has passed on and the game has not taken in (`MAX_PENDING`).
    pending: Arc<AtomicUsize>,
    /// When it connected (`net::UNSEATED_FOR`).
    pub since: Instant,
    /// The session's: the player it plays, once its hello has been accepted (the host's links); the host's link on a joining machine
    /// has none.
    pub player: Option<PlayerId>,
    /// The session's (the host): it asked what the match is (once only).
    pub asked: bool,
    /// The session's (the host): its battle has loaded and its hello was accepted (Waiting For Players).
    pub loaded: bool,
}

/// A peer's connections (module doc).
pub(super) struct Transport {
    events: Mutex<Receiver<Event>>,
    tx: Sender<Event>,
    pub links: Vec<Link>,
    /// The id the next link gets (the host's machine ids follow it: `net::machine_of`).
    pub next_id: usize,
    /// The writer threads of the links this machine left on (`leave_all`): `flush` waits for them when the program exits.
    leaving: Vec<Arc<AtomicBool>>,
    /// The host: tells its listening thread to stop (and free the port) once the peer is gone.
    stop: Arc<AtomicBool>,
}

impl Transport {
    /// No connections yet, and the sender the threads report through (a joining machine's first stream comes this way).
    pub fn new() -> (Self, Sender<Event>) {
        let (tx, rx) = channel();
        let transport = Transport { events: Mutex::new(rx), tx: tx.clone(), links: vec![], next_id: 0, leaving: vec![], stop: Arc::new(AtomicBool::new(false)) };
        (transport, tx)
    }

    /// The host takes the machines that connect to `listener` (polled, so the thread, and the port, end with the transport: a game
    /// hosted again from the menus binds the port anew).
    pub fn listen(&mut self, listener: TcpListener) {
        let (stop, tx) = (self.stop.clone(), self.tx.clone());
        let _ = listener.set_nonblocking(true);
        spawn("net-listen", move || {
            while !stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        if tx.send(Event::Connected(stream)).is_err() {
                            return;
                        }
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(50)),
                }
            }
        });
    }

    /// The next thing the threads reported, if any.
    pub fn next(&mut self) -> Option<Event> {
        let event = self.events.get_mut().ok()?.try_recv().ok()?;
        if let Event::Message(id, _) = &event
            && let Some(l) = self.links.iter().find(|l| l.id == *id)
        {
            l.pending.fetch_sub(1, Ordering::Relaxed);
        }
        Some(event)
    }

    /// A new stream (`Event::Connected`) becomes a link with its reader and writer threads: its id, or none when it is refused (a host
    /// with `MAX_LINKS` already, `host`) or a thread cannot start.
    pub fn add(&mut self, stream: TcpStream, host: bool) -> Option<usize> {
        if host && self.links.len() >= MAX_LINKS {
            warn!("network: refused a connection: {MAX_LINKS} are open");
            let _ = stream.shutdown(Shutdown::Both);
            return None;
        }
        let id = self.next_id;
        self.next_id += 1;
        let _ = stream.set_nodelay(true);
        let read = stream.try_clone().ok()?;
        let _ = read.set_read_timeout(Some(SILENT_FOR));
        let (out, queue) = sync_channel(MAX_QUEUED);
        let flushed = Arc::new(AtomicBool::new(false));
        let (done, tx) = (flushed.clone(), self.tx.clone());
        if !spawn("net-write", move || writer(id, stream, queue, tx, done)) {
            return None;
        }
        let tx = self.tx.clone();
        let pending = Arc::new(AtomicUsize::new(0));
        let count = pending.clone();
        // Without its reader the link cannot work: dropping `out` ends its writer, which closes the stream.
        let reading = spawn("net-read", move || {
            let mut r = BufReader::new(read);
            loop {
                let event = match read_message(&mut r) {
                    Ok(Some(Msg::Ping)) => continue,
                    Ok(Some(_)) if count.fetch_add(1, Ordering::Relaxed) >= MAX_PENDING => {
                        Event::Closed(id, format!("it sent over {MAX_PENDING} messages before this machine could take them in"))
                    }
                    Ok(Some(msg)) => Event::Message(id, msg),
                    Ok(None) => Event::Closed(id, "it closed the connection".into()),
                    Err(e) => Event::Closed(id, e),
                };
                let last = matches!(event, Event::Closed(..));
                if tx.send(event).is_err() || last {
                    return;
                }
            }
        });
        if !reading {
            return None;
        }
        self.links.push(Link { id, out, flushed, pending, since: Instant::now(), player: None, asked: false, loaded: false });
        Some(id)
    }

    /// Link `id`, if it is still there.
    pub fn link(&self, id: usize) -> Option<&Link> {
        self.links.iter().find(|l| l.id == id)
    }

    /// Link `id`, to change what the session knows of it.
    pub fn link_mut(&mut self, id: usize) -> Option<&mut Link> {
        self.links.iter_mut().find(|l| l.id == id)
    }

    /// The links that play a seat (the host's), but `except`.
    pub fn seated(&self, except: Option<usize>) -> Vec<usize> {
        self.links.iter().filter(|l| l.player.is_some() && Some(l.id) != except).map(|l| l.id).collect()
    }

    /// Every link.
    pub fn all(&self) -> Vec<usize> {
        self.links.iter().map(|l| l.id).collect()
    }

    /// Queues `msg` for each of `ids`' writer threads, encoded once, never waiting; a link whose queue is full ends (reported like a
    /// closed stream).
    pub fn write_to(&mut self, ids: Vec<usize>, msg: &Msg) {
        let line = encode(msg);
        for id in ids {
            let Some(link) = self.links.iter_mut().find(|l| l.id == id) else { continue };
            if let Err(TrySendError::Full(_)) = link.out.try_send(line.clone()) {
                let _ = self.tx.send(Event::Closed(id, format!("it stopped taking messages ({MAX_QUEUED} waiting)")));
            }
        }
    }

    /// Ends link `id`: its writer thread sends what is queued (a refusal), then closes the stream, which ends its reader thread.
    pub fn remove(&mut self, id: usize) {
        if let Some(i) = self.links.iter().position(|l| l.id == id) {
            drop(self.links.remove(i));
        }
    }

    /// Ends every link after what is queued (a bye) has gone; `flush` waits for that at the program's exit.
    pub fn leave_all(&mut self) {
        self.leaving.extend(std::mem::take(&mut self.links).into_iter().map(|l| l.flushed));
    }

    /// Waits up to a second for the links `leave_all` ended to send what was queued.
    pub fn flush(&mut self) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(1) && !self.leaving.iter().all(|f| f.load(Ordering::Relaxed)) {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A link with no stream, for tests of the session without the network: its id and what the session writes to it.
    #[cfg(test)]
    pub fn test_link(&mut self) -> (usize, Receiver<Vec<u8>>) {
        let id = self.next_id;
        self.next_id += 1;
        let (out, queue) = sync_channel(MAX_QUEUED);
        let flushed = Arc::new(AtomicBool::new(true));
        self.links.push(Link { id, out, flushed, pending: Arc::new(AtomicUsize::new(0)), since: Instant::now(), player: None, asked: false, loaded: false });
        (id, queue)
    }

    /// A message as if link `id` had sent it (tests of the session without the network).
    #[cfg(test)]
    pub fn inject(&self, id: usize, msg: Msg) {
        let _ = self.tx.send(Event::Message(id, msg));
    }
}

/// The streams close with the transport (their reader threads hold clones, which would keep them open), and the host's port is freed.
impl Drop for Transport {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Dropping the links lets each writer thread send what is queued and close its stream.
        self.links.clear();
    }
}

/// A link's writer thread: sends each queued message, a `ping` when nothing was queued for `PING_EVERY`, and once the link is dropped
/// (its sender gone) and the queue sent, closes the stream (which also ends its reader thread). A write that fails or is stuck for
/// `SILENT_FOR` ends the link.
fn writer(id: usize, mut stream: TcpStream, queue: Receiver<Vec<u8>>, tx: Sender<Event>, flushed: Arc<AtomicBool>) {
    let _ = stream.set_write_timeout(Some(SILENT_FOR));
    let ping = encode(&Msg::Ping);
    loop {
        let line = match queue.recv_timeout(PING_EVERY) {
            Ok(line) => line,
            Err(RecvTimeoutError::Timeout) => ping.clone(),
            Err(RecvTimeoutError::Disconnected) => break,
        };
        if let Err(e) = stream.write_all(&line) {
            let why = match e.kind() {
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => format!("it took nothing in for {} s", SILENT_FOR.as_secs()),
                _ => format!("the connection broke ({e})"),
            };
            let _ = tx.send(Event::Closed(id, why));
            break;
        }
    }
    let _ = stream.shutdown(Shutdown::Both);
    flushed.store(true, Ordering::Relaxed);
}

/// Starts a named thread; false (logged) when the system refuses one, where `std::thread::spawn` would panic (#750 O).
pub(super) fn spawn(name: &str, f: impl FnOnce() + Send + 'static) -> bool {
    match std::thread::Builder::new().name(name.into()).spawn(f) {
        Ok(_) => true,
        Err(e) => {
            error!("network: cannot start a thread for the connection ({e})");
            false
        }
    }
}

#[allow(unused)]
fn _uses() {
    info!("");
}
