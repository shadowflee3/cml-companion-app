//! Where the member is in the game, as far as its telemetry says: for danger reports, "Send my spot", and to know which
//! reports of others are about the same game server.

use sc_telemetry_proto::v1::TelemetryStreamResponse;
use sha2::{Digest, Sha256};

use crate::snapshot;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Here {
    /// The smallest place that the game names, such as `Daymar`.
    pub place: Option<String>,
    /// Where a quantum jump goes.
    pub to: Option<String>,
    pub ship: Option<String>,
    /// The game server. The game only says it with "Game Telemetry Debug Info" on in its options.
    pub server: Option<String>,
    pub server_name: Option<String>,
}

impl Here {
    pub fn of(frame: &TelemetryStreamResponse) -> Self {
        let text = |text: &str| (!text.is_empty()).then(|| text.to_owned());
        let location = snapshot::actor(frame).and_then(|actor| actor.location.as_ref());
        let ship = snapshot::vehicle(frame);
        let jump = ship.and_then(|ship| ship.quantum_travel.as_ref()).and_then(|jump| jump.destination.as_ref());
        let (id, name) = snapshot::server(frame);
        Here {
            place: location.and_then(|l| l.hierarchy.iter().rev().find_map(|part| text(&part.display_name))),
            to: jump.and_then(|to| text(&to.display_name)),
            ship: ship.and_then(|ship| text(&ship.name)),
            server: id.or_else(|| name.clone()),
            server_name: name,
        }
    }

    /// Stands for the game server. CML.tools gives this in place of the server's name, which not every member may see.
    pub fn server_key(&self) -> Option<String> {
        let hash = Sha256::digest(format!("cml-server:{}", self.server.as_ref()?));
        Some(hash.iter().take(8).map(|byte| format!("{byte:02x}")).collect())
    }
}

#[cfg(all(test, feature = "mock"))]
mod tests {
    use super::*;
    use crate::mock;

    #[test]
    fn knows_the_place_the_ship_and_the_server() {
        let frames = mock::frames("TestPilot", 0);
        let jumping = frames.iter().map(Here::of).find(|here| here.to.is_some()).unwrap();
        assert_eq!(jumping.to.as_deref(), Some("Port Tressler"));
        assert_eq!(jumping.ship.as_deref(), Some("Drake Cutlass Black"));
        assert!(!jumping.place.unwrap().contains('>'));
        assert_eq!(jumping.server.as_deref(), Some("pub_use1b_mock_042"));
    }

    /// The same as `serverKey` on CML.tools: `printf 'cml-server:A1' | sha256sum`.
    #[test]
    fn the_server_has_the_same_stand_in_as_on_the_site() {
        let here = Here { server: Some("A1".into()), ..Default::default() };
        assert_eq!(here.server_key().as_deref(), Some("e217418910d1b281"));
        assert_eq!(Here::default().server_key(), None);
    }
}
