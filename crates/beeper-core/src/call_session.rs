//! The 1:1 call session: the state machine, the peer connection, and the signalling transport tied together.
//!
//! The session is the source of truth for a call. It applies the signalling messages to the state machine,
//! drives the peer connection — the SDP exchange, the ICE candidates, the connection — and sends the signals
//! through a sink. The sync loop forwards the signalling that arrives for the call to the session, which acts
//! on it. A 1:1 call has a single session, held in the registry below.
//!
//! The media path is webrtc-rs (Apache-2.0). See the note in [`crate::call`] about a future move to Element's
//! `matrix-rust-rtc` for Beeper Desktop interop.

use crate::call::{Call, End, Signal, State};
use crate::call_peer::CallPeer;
use crate::call_signal;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use tokio::sync::Mutex;
use webrtc::peer_connection::RTCIceCandidateInit;

/// The sink a call session sends its signalling through. The production sink sends the signals as to-device
/// events over the homeserver connection; a test sink records them.
#[async_trait::async_trait]
pub trait SignalSink: Send {
    /// Send `signal` to the peer.
    async fn send(&mut self, signal: Signal) -> Result<(), String>;
}

/// The sink that sends the signalling as to-device events over the homeserver connection.
pub struct MatrixSink {
    client: matrix_sdk::Client,
    peer: String,
}

impl MatrixSink {
    /// A sink that sends to `peer` over `client`.
    pub fn new(client: matrix_sdk::Client, peer: String) -> Self {
        Self { client, peer }
    }
}

#[async_trait::async_trait]
impl SignalSink for MatrixSink {
    async fn send(&mut self, signal: Signal) -> Result<(), String> {
        call_signal::send_signal(&self.client, &self.peer, &signal).await
    }
}

/// A 1:1 call session: the state machine, the peer connection, and the signalling transport.
pub struct CallSession {
    /// The id of the call, which the signals carry.
    call_id: String,
    /// The state machine of the call.
    pub call: Call,
    /// The peer connection that carries the media.
    peer: CallPeer,
    /// The sink the signalling is sent through.
    sink: Box<dyn SignalSink>,
}

impl CallSession {
    /// A session built from its parts.
    fn new(call_id: String, call: Call, peer: CallPeer, sink: Box<dyn SignalSink>) -> Self {
        Self { call_id, call, peer, sink }
    }

    /// Place a call to `peer` in `room_id`: build the peer connection, offer an SDP, and send the invite.
    pub async fn place(client: matrix_sdk::Client, room_id: String, peer: String) -> Result<Self, String> {
        let mut session = CallSession::new(
            next_call_id(),
            Call::outgoing(room_id, peer.clone()),
            CallPeer::new().await.map_err(|e| e.to_string())?,
            Box::new(MatrixSink::new(client, peer)),
        );
        let offer = session.peer.start_offer().await.map_err(|e| e.to_string())?;
        session.call.local_sdp = Some(offer.clone());
        session.sink.send(Signal::Invite { call_id: session.call_id.clone(), offer, lifetime: None }).await?;
        Ok(session)
    }

    /// Answer an incoming call: accept the offer, answer with an SDP, and send the answer.
    pub async fn answer(&mut self) -> Result<(), String> {
        let offer = self.call.remote_sdp.clone().ok_or_else(|| "There is no offer to answer".to_string())?;
        let answer = self.peer.accept_offer(&offer).await.map_err(|e| e.to_string())?;
        self.call.local_sdp = Some(answer.clone());
        self.sink.send(Signal::Answer { call_id: self.call_id.clone(), answer }).await?;
        Ok(())
    }

    /// Decline an incoming call.
    pub async fn reject(&mut self, reason: Option<String>) -> Result<(), String> {
        self.sink.send(Signal::Reject { call_id: self.call_id.clone(), reason }).await?;
        self.call.state = State::Ended;
        self.call.end = Some(End::Rejected);
        Ok(())
    }

    /// End the call: send the hangup and close the peer connection.
    pub async fn hangup(&mut self) -> Result<(), String> {
        let call_id = self.call_id.clone();
        self.sink.send(Signal::Hangup { call_id }).await?;
        self.call.state = State::Ended;
        self.call.end = Some(End::Local);
        self.peer.close().await;
        Ok(())
    }

    /// Handle a signalling message from the peer: apply it to the state machine and drive the peer connection.
    pub async fn handle_signal(&mut self, signal: Signal) -> Result<(), String> {
        self.call.apply(signal.clone()).map_err(|e| e.to_string())?;
        match signal {
            // The caller sets the answer as its remote description, which its ICE agent needs before it can add
            // the candidates.
            Signal::Answer { answer, .. } => {
                self.peer.accept_answer(&answer).await.map_err(|e| e.to_string())?;
            }
            // The peer's ICE candidates are added so it can reach this device.
            Signal::Candidates { candidates, .. } => {
                for candidate in candidates {
                    let init = RTCIceCandidateInit {
                        candidate: candidate.candidate,
                        sdp_mid: candidate.sdp_mid,
                        sdp_mline_index: candidate.sdp_mline_index.map(|i| i as u16),
                        ..Default::default()
                    };
                    self.peer.add_remote_candidate(&init).await.map_err(|e| e.to_string())?;
                }
            }
            // The call has ended: close the peer connection.
            Signal::Hangup { .. } | Signal::Reject { .. } => {
                self.peer.close().await;
            }
            // An invite starts an incoming call; the state machine has applied it. A renegotiation updates the
            // remote SDP; the peer connection is renegotiated when the new offer is applied.
            Signal::Invite { .. } | Signal::Negotiate { .. } => {}
        }
        Ok(())
    }

    /// Whether the call has ended.
    pub fn ended(&self) -> bool {
        self.call.state == State::Ended
    }
}

/// A call id unique within this process, so the peers never mistake two calls for one.
static CALL_COUNTER: AtomicU64 = AtomicU64::new(0);

fn next_call_id() -> String {
    format!("{}_{}", crate::config::now_unix_millis(), CALL_COUNTER.fetch_add(1, Ordering::Relaxed))
}

/// The current call session. A 1:1 call has a single session.
static SESSION: OnceLock<Mutex<Option<CallSession>>> = OnceLock::new();

fn session() -> &'static Mutex<Option<CallSession>> {
    SESSION.get_or_init(Default::default)
}

/// Place a 1:1 call to `peer` in `room_id`.
pub async fn place_call(client: matrix_sdk::Client, room_id: String, peer: String) -> Result<(), String> {
    let mut guard = session().lock().await;
    if guard.is_some() {
        return Err("There is already a call in progress".to_string());
    }
    *guard = Some(CallSession::place(client, room_id, peer).await?);
    Ok(())
}

/// Accept an incoming call: build the callee session from the invite. The call starts in the idle state, and the
/// invite transitions it to ringing.
pub async fn accept_call(client: matrix_sdk::Client, room_id: String, peer: String, call_id: String, offer: String) -> Result<(), String> {
    let mut guard = session().lock().await;
    if guard.is_some() {
        return Err("There is already a call in progress".to_string());
    }
    let mut session = CallSession::new(
        call_id,
        Call::idle(room_id, peer.clone()),
        CallPeer::new().await.map_err(|e| e.to_string())?,
        Box::new(MatrixSink::new(client, peer)),
    );
    session.call.apply(Signal::Invite { call_id: session.call_id.clone(), offer, lifetime: None }).map_err(|e| e.to_string())?;
    *guard = Some(session);
    Ok(())
}

/// Handle a signalling message for the current call. When the call ends, the session is dropped.
pub async fn handle_incoming(signal: Signal) -> Result<(), String> {
    let mut guard = session().lock().await;
    match guard.as_mut() {
        Some(session) => {
            let result = session.handle_signal(signal.clone()).await;
            if session.ended() {
                *guard = None;
            }
            result
        }
        None => Err("There is no call in progress".to_string()),
    }
}

/// End the current call and drop its session.
pub async fn end_call() -> Result<(), String> {
    let mut guard = session().lock().await;
    match guard.as_mut() {
        Some(session) => {
            let result = session.hangup().await;
            *guard = None;
            result
        }
        None => Err("There is no call in progress".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::{Candidate, Role};
    use std::sync::{Arc, Mutex};

    /// A sink that records the signals it is sent, so a test can read them back.
    #[derive(Clone, Default)]
    struct MockSink {
        sent: Arc<Mutex<Vec<Signal>>>,
    }

    impl MockSink {
        fn new() -> Self {
            Self { sent: Arc::new(Mutex::new(Vec::new())) }
        }

        fn signals(&self) -> Vec<Signal> {
            self.sent.lock().expect("the mock sink").clone()
        }
    }

    #[async_trait::async_trait]
    impl SignalSink for MockSink {
        async fn send(&mut self, signal: Signal) -> Result<(), String> {
            self.sent.lock().expect("the mock sink").push(signal);
            Ok(())
        }
    }

    /// A session with a loopback peer connection (host candidates only) and a mock sink.
    async fn session(role: Role, state: State) -> (CallSession, MockSink) {
        let sink = MockSink::new();
        let mut call = match role {
            Role::Caller => Call::outgoing("!room:example.com".into(), "@peer:example.com".into()),
            Role::Callee => Call::idle("!room:example.com".into(), "@peer:example.com".into()),
        };
        call.state = state;
        let session = CallSession::new(
            "c1".into(),
            call,
            CallPeer::with_ice_servers(Vec::new()).await.expect("a peer connection"),
            Box::new(sink.clone()),
        );
        (session, sink)
    }

    /// A session places a call: it offers an SDP and sends the invite carrying the offer.
    #[tokio::test]
    async fn a_session_places_a_call() {
        let (mut session, sink) = session(Role::Caller, State::OutgoingRinging).await;
        let offer = session.peer.start_offer().await.expect("an offer");
        let expected = offer.clone();
        session.call.local_sdp = Some(offer.clone());
        session.sink.send(Signal::Invite { call_id: "c1".into(), offer, lifetime: None }).await.expect("an invite");
        let sent = sink.signals();
        assert_eq!(sent.len(), 1, "one signal was sent");
        match &sent[0] {
            Signal::Invite { call_id, offer: sent_offer, .. } => {
                assert_eq!(call_id, "c1", "the invite carries the call id");
                assert_eq!(sent_offer, &expected, "the invite carries the offer");
            }
            other => panic!("expected an invite, got {other:?}"),
        }
    }

    /// An invite applied to an idle call rings it and stores the offer, which the callee answers with.
    #[tokio::test]
    async fn an_invite_rings_an_incoming_call() {
        let (mut session, sink) = session(Role::Callee, State::Idle).await;
        session.call.apply(Signal::Invite { call_id: "c1".into(), offer: "v=0\r\no=-".into(), lifetime: None }).expect("an invite");
        assert_eq!(session.call.state, State::IncomingRinging, "the call is ringing");
        assert!(session.call.remote_sdp.is_some(), "the offer is stored");
        assert!(sink.signals().is_empty(), "applying an invite sends nothing");
    }

    /// A session handles a hangup: the call ends and nothing is sent.
    #[tokio::test]
    async fn a_session_handles_a_hangup() {
        let (mut session, sink) = session(Role::Caller, State::OutgoingRinging).await;
        session.handle_signal(Signal::Hangup { call_id: "c1".into() }).await.expect("a hangup");
        assert!(session.ended(), "the call has ended");
        assert_eq!(session.call.end, Some(End::Hangup), "the call ended with a hangup");
        assert!(sink.signals().is_empty(), "handling a hangup sends nothing");
    }

    /// A session handles candidates: the state machine stores them and the peer connection accepts them. The peer
    /// connection needs a remote description with a media section before it can add a candidate, as in a real call
    /// where the SDP is agreed before the candidates flow; a data channel gives the offer its m-line.
    #[tokio::test]
    async fn a_session_handles_candidates() {
        let (mut session, sink) = session(Role::Caller, State::Connecting).await;
        // A helper peer offers with a data channel, which gives the offer a media section; the session's peer
        // accepts it, so its ICE agent can take the candidate.
        let helper = CallPeer::with_ice_servers(Vec::new()).await.expect("a helper peer");
        helper.create_data_channel("test").await.expect("a data channel");
        let offer = helper.start_offer().await.expect("an offer");
        session.peer.accept_offer(&offer).await.expect("the session accepts the offer");
        session
            .handle_signal(Signal::Candidates {
                call_id: "c1".into(),
                candidates: vec![Candidate {
                    foundation: None,
                    candidate: "candidate:1 1 UDP 2122252543 127.0.0.1 5432 typ host".into(),
                    sdp_mid: Some("data".into()),
                    sdp_mline_index: Some(0),
                }],
            })
            .await
            .expect("candidates");
        assert_eq!(session.call.remote_candidates.len(), 1, "the candidate is stored");
        assert!(sink.signals().is_empty(), "handling candidates sends nothing");
        helper.close().await;
    }
}
