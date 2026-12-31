// Desktop controls use the receiver's existing command queue. No second
// tuning owner, audio stream or decoder session is created by a window.
use crate::{Action, web::Hub};
use std::sync::mpsc::SyncSender;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{run, warn_duplicate};
#[cfg(any(windows, target_os = "macos"))]
mod native;
#[cfg(any(windows, target_os = "macos"))]
pub use native::{run, warn_duplicate};

pub struct Desktop {
    pub url: String,
    pub hub: Hub,
    pub tx: SyncSender<Action>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Status,
    Show,
    Spy,
    Tuning,
    Skim,
    Quit,
}
const ITEMS: [Item; 6] = [
    Item::Status,
    Item::Show,
    Item::Spy,
    Item::Tuning,
    Item::Skim,
    Item::Quit,
];

#[derive(Debug, PartialEq, Eq)]
pub struct State {
    connected: bool,
    ready: bool,
    status: &'static str,
    server: bool,
    remote: bool,
    decoding: bool,
}
impl State {
    pub fn from_events(state: &str, spy: &str) -> Self {
        let mut fields = state.split('|');
        let mode = fields.next().unwrap_or_default();
        let mut server = spy.split('|').skip(1);
        let running = matches!(server.next(), Some("Listening" | "Connected" | "Streaming"));
        let remote = server.next() == Some("1");
        let failure = server.nth(1).is_some_and(|s| !s.is_empty());
        Self {
            connected: mode == "live",
            ready: matches!(mode, "live" | "demo"),
            status: match mode {
                "live" if failure => "V7 connected · SpyServer error",
                "live" => "SimpSDR V7 connected",
                "demo" if failure => "Demo · SpyServer error",
                "demo" => "Demo · No hardware",
                "boot" => "V7 offline · Boot drive detected",
                _ => "SimpSDR V7 disconnected",
            },
            server: running,
            remote,
            decoding: fields.nth(8) == Some("1"),
        }
    }
    fn entry(&self, item: Item) -> (&'static str, bool) {
        match item {
            Item::Status => (self.status, false),
            Item::Show => ("Show receiver", true),
            Item::Spy => (
                if self.server {
                    "Stop SpyServer"
                } else {
                    "Start SpyServer"
                },
                self.ready,
            ),
            Item::Tuning => (
                if self.remote {
                    "Lock tuning to driver"
                } else {
                    "Allow client tuning"
                },
                self.ready,
            ),
            Item::Skim => (
                if self.decoding {
                    "Stop decoding"
                } else {
                    "Start decoding"
                },
                self.ready,
            ),
            Item::Quit => ("Quit SimpSDRdrv", true),
        }
    }
}
impl Desktop {
    fn command(&self, item: Item) {
        let state = self.hub.desktop_state();
        if !state.entry(item).1 {
            return;
        }
        let action = match item {
            Item::Spy => Action::Server(!state.server),
            Item::Tuning => Action::Control(!state.remote),
            Item::Skim => Action::Skim(!state.decoding),
            _ => return,
        };
        if self.tx.try_send(action).is_err() {
            eprintln!("Receiver command queue is busy");
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tray_follows_receiver_and_browser() {
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        let d = Desktop {
            tx,
            hub: Hub(Default::default()),
            url: String::new(),
        };
        for mode in ["wait|Scanning", "boot|1", "demo|7042000|96000|0|0|CW FT8"] {
            d.hub.state(mode.into());
            assert!(!d.hub.desktop_state().connected);
            assert_eq!(
                d.hub.desktop_state().entry(Item::Spy).1,
                mode.starts_with("demo")
            );
        }
        // Skimming can be enabled with no mode in the tuned passband.
        d.hub
            .session("live|8000000|96000|0|0|||0|7952000,7952000|1".into());
        assert!(d.hub.desktop_state().decoding);
        assert!(d.hub.desktop_state().connected);
        d.command(Item::Spy);
        assert_eq!(rx.recv().unwrap(), Action::Server(true));
        d.hub.spy("spy|Streaming|1|127.0.0.1:5555|".into());
        for item in [Item::Spy, Item::Tuning, Item::Skim] {
            d.command(item);
        }
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            [
                Action::Server(false),
                Action::Control(false),
                Action::Skim(false)
            ]
        );
        d.hub.state("wait|USB lost".into());
        d.command(Item::Spy);
        assert!(!d.hub.desktop_state().connected && rx.try_recv().is_err());
    }
}
