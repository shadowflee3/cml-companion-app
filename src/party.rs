//! Who is in the member's party, read from Game.log, so that the site can say to the org's leads when somebody from their
//! blacklist joins an op. Off until the member turns it on under My profile, and only during an op: the site says
//! when (`check_party`).
//!
//! What is sent is who is in the party: the game's number for each of them, and the name where the log has it. The site
//! compares that with the leads' list of people and organizations, and looks at their public RSI page for the latter. It keeps nothing
//! about people it finds nothing on. Nothing else about them is sent, such as where they are or what they do.
//!
//! The game writes these (5.0, English). A notification has its text on two lines, and comes back later with other words:
//!   <time> [Notice] <SHUDEvent_OnNotification> Added notification "New Member Joined
//!   <time> NAME has joined the party.: " [34] to queue. [...]
//! "Member Left" / "NAME has left the party." is the same. For each member, also those who were there before, comes
//!   <time> [Notice] <CPartyMarkerComponent RWES> Streamed in party marker id 989. TrackedEntityId: 219957763898 [...]
//! with their number and no name. It follows within a second after they joined. "Streaming out" is written when they leave
//! and also when they go offline or change servers; coming back writes "Streamed in" again.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{json, Value};

use crate::gamelog::{self, Tail};

const NOTIFICATION: &str = "<SHUDEvent_OnNotification> Added notification \"";
const JOINED: &str = " has joined the party.";
const LEFT: &str = " has left the party.";
const MARKER: &str = "<CPartyMarkerComponent ";
/// The player closed the game.
const QUIT: &str = "<SystemQuit>";
const OWN: &str = "<AccountLoginCharacterStatus_Character>";
/// A party has room for fewer. This only keeps an odd log from filling the memory.
const MAX_PEOPLE: usize = 200;
/// A handle has 3 to 30 letters.
const MAX_NAME: usize = 40;
/// So long after somebody joined, their number belongs to them, in milliseconds.
const BELONGS: i64 = 5_000;
/// The game writes something every few minutes at least. A log that is older is from a game that crashed.
const OLD: Duration = Duration::from_secs(15 * 60);

/// Somebody in the party. At least one of the two is known.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Person {
    pub number: Option<u64>,
    pub name: Option<String>,
}

/// The party as the log tells it.
#[derive(Default)]
pub struct Party {
    /// Number and, once a line had both, name.
    numbers: BTreeMap<u64, Option<String>>,
    /// Who joined and has no number yet, with the time.
    names: Vec<(String, i64)>,
    own: Option<u64>,
    /// The last line began a party notification: the name is on the next one.
    halfway: bool,
}

impl Party {
    pub fn read(&mut self, text: &str) {
        for line in text.lines() {
            self.line(line);
        }
    }

    /// Everybody but the member.
    pub fn people(&self) -> Vec<Person> {
        let numbers = self.numbers.iter().filter(|(number, _)| Some(**number) != self.own);
        let mut people: Vec<_> =
            numbers.map(|(number, name)| Person { number: Some(*number), name: name.clone() }).collect();
        people.extend(self.names.iter().map(|(name, _)| Person { number: None, name: Some(name.clone()) }));
        people.sort();
        people
    }

    fn line(&mut self, line: &str) {
        if std::mem::take(&mut self.halfway) {
            let words = line.split_once("> ").map_or("", |(_, words)| words);
            if let Some(name) = before(words, JOINED) {
                self.joined(name, time_of(line));
            } else if let Some(name) = before(words, LEFT) {
                self.left(name);
            }
            return;
        }
        if let Some((_, text)) = line.split_once(NOTIFICATION) {
            // Only the text up to the end of the line. One that ends on the same line has a quote.
            self.halfway = matches!(text.trim(), "New Member Joined" | "Member Left");
        } else if line.contains(MARKER) {
            let number = line.split_once("TrackedEntityId: ").and_then(|(_, rest)| number_at(rest));
            match number {
                Some(number) if line.contains("> Streamed in party marker") => self.came(number, time_of(line)),
                Some(number) if line.contains("> Streaming out party marker") => {
                    self.numbers.remove(&number);
                }
                _ => {}
            }
        } else if line.contains(QUIT) {
            *self = Party::default();
        } else if line.contains(OWN) {
            self.own = line.split_once(" geid ").and_then(|(_, rest)| number_at(rest)).or(self.own);
        } else if self.numbers.values().any(Option::is_none) {
            self.name_in(line);
        }
    }

    fn joined(&mut self, name: &str, at: i64) {
        self.left(name);
        if self.names.len() < MAX_PEOPLE {
            self.names.push((name.to_owned(), at));
        }
    }

    fn left(&mut self, name: &str) {
        self.names.retain(|(other, _)| other != name);
        self.numbers.retain(|_, other| other.as_deref() != Some(name));
    }

    /// Somebody's number. It belongs to the one who just joined, if there is only one it can belong to.
    fn came(&mut self, number: u64, at: i64) {
        let just: Vec<usize> =
            (0..self.names.len()).filter(|&i| (0..=BELONGS).contains(&(at - self.names[i].1))).collect();
        let known = self.numbers.get(&number).cloned().flatten();
        let name = match just[..] {
            [only] if known.is_none() && Some(number) != self.own => Some(self.names.remove(only).0),
            _ => known,
        };
        if self.numbers.len() < MAX_PEOPLE {
            self.numbers.insert(number, name);
        }
    }

    /// Other lines have a name beside a number now and then: `'NAME' [NUMBER]` and `id = NUMBER name = NAME`. Only looked at
    /// for people in the party.
    fn name_in(&mut self, line: &str) {
        let (quoted, owned) = (line.contains("' ["), line.contains(" name = "));
        if !quoted && !owned {
            return;
        }
        for (number, name) in self.numbers.iter_mut().filter(|(_, name)| name.is_none()) {
            let by_quote = || {
                let (rest, _) = line.split_once(&format!("' [{number}]"))?;
                rest.rsplit_once('\'').map(|(_, name)| name)
            };
            let by_owner = || {
                let (_, rest) = line.split_once(&format!(" id = {number} name = "))?;
                rest.split(' ').next()
            };
            *name = by_quote().or_else(by_owner).filter(|name| is_name(name)).map(str::to_owned);
        }
        // Somebody who joined and got their number this way isn't there twice.
        self.names.retain(|(name, _)| !self.numbers.values().any(|other| other.as_deref() == Some(name)));
    }
}

fn before<'a>(words: &'a str, end: &str) -> Option<&'a str> {
    words.split_once(end).map(|(name, _)| name.trim()).filter(|name| is_name(name))
}

/// The game writes 'none' when it doesn't know the name.
fn is_name(name: &str) -> bool {
    let letters = name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    (1..=MAX_NAME).contains(&name.len()) && letters && !["none", "unknown", "null"].contains(&&*name.to_lowercase())
}

fn number_at(text: &str) -> Option<u64> {
    let end = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    text[..end].parse().ok().filter(|&number| number > 0)
}

/// Milliseconds since midnight of `<2026-12-31T02:28:23.034Z>`: only used for lines that follow each other.
fn time_of(line: &str) -> i64 {
    let digits = |from: usize, to: usize| line.get(from..to).and_then(|text| text.parse::<i64>().ok()).unwrap_or(0);
    ((digits(12, 14) * 60 + digits(15, 17)) * 60 + digits(18, 20)) * 1000 + digits(21, 24)
}

/// What the site gets.
pub fn message(people: &[Person]) -> Value {
    let person = |person: &Person| {
        let mut one = json!({});
        if let Some(number) = person.number {
            // As text: JavaScript and others round numbers this long.
            one["id"] = json!(number.to_string());
        }
        if let Some(name) = &person.name {
            one["name"] = json!(name);
        }
        one
    };
    json!({ "people": people.iter().map(person).collect::<Vec<_>>() })
}

/// Follows Game.log while the site wants to know.
#[derive(Default)]
pub struct PartyWatch {
    tail: Option<Tail>,
    party: Party,
    /// What the site has.
    sent: Option<Vec<Person>>,
}

impl PartyWatch {
    /// The people, when they are others than the site has. The log is read from its start, because the party can be older
    /// than the op.
    pub fn look(&mut self, game_folder: Option<&str>) -> Option<Vec<Person>> {
        let log = gamelog::current_log(&gamelog::find_folder(game_folder)?);
        if self.tail.as_ref().is_none_or(|tail| tail.path() != log) {
            self.tail = Some(Tail::new(log));
            self.party = Party::default();
        }
        let tail = self.tail.as_mut()?;
        loop {
            // The game starts a new log each time, and that player is in no party yet.
            if tail.began_anew() {
                self.party = Party::default();
            }
            let text = tail.new_text();
            if text.is_empty() {
                break;
            }
            self.party.read(&text);
        }
        let people = if tail.quiet_for() < OLD { self.party.people() } else { Vec::new() };
        let news = self.sent.as_ref() != Some(&people) && !(people.is_empty() && self.sent.is_none());
        news.then_some(people)
    }

    pub fn was_sent(&mut self, people: Vec<Person>) {
        self.sent = Some(people);
    }

    /// Forgets everybody: the op is over, or the member switched this off.
    pub fn forget(&mut self) {
        *self = PartyWatch::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(at: &str, first: &str, second: &str) -> String {
        let t = format!("<2026-12-31T02:28:{at}Z>");
        // As the game does: the same text again in the lines after it.
        format!(
            "{t} [Notice] <SHUDEvent_OnNotification> Added notification \"{first}\r\n{t} {second}: \" [34] to queue. New queue size: 1\r\n\
             {t}    \"{first}\r\n{t} {second}: \" [34]\r\n\
             {t} [Notice] <UpdateNotificationItem> Notification \"{first}\r\n{t} {second}: \" [34], Action: Next [Comms]\r\n"
        )
    }

    fn joined(at: &str, name: &str) -> String {
        note(at, "New Member Joined", &format!("{name} has joined the party."))
    }

    fn marker(at: &str, number: u64) -> String {
        format!("<2026-12-31T02:28:{at}Z> [Notice] <CPartyMarkerComponent RWES> Streamed in party marker id 1070. TrackedEntityId: {number} [Team_GameServices]\r\n")
    }

    fn person(number: impl Into<Option<u64>>, name: impl Into<Option<&'static str>>) -> Person {
        Person { number: number.into(), name: name.into().map(str::to_owned) }
    }

    fn party(text: &str) -> Party {
        let mut party = Party::default();
        party.read(text);
        party
    }

    #[test]
    fn a_name_and_the_number_after_it_belong_together() {
        let log = joined("23.034", "Test-Griefer_1") + &marker("23.335", 938_588_364_222);
        assert_eq!(party(&log).people(), [person(938_588_364_222, "Test-Griefer_1")]);
    }

    #[test]
    fn the_name_counts_before_the_number_is_there() {
        assert_eq!(party(&joined("23.034", "Late")).people(), [person(None, "Late")]);
    }

    #[test]
    fn two_who_join_at_once_are_not_mixed_up() {
        let log = joined("23.034", "One") + &joined("23.100", "Two") + &marker("23.335", 11) + &marker("23.340", 12);
        let expected = [person(None, "One"), person(None, "Two"), person(11, None), person(12, None)];
        assert_eq!(party(&log).people(), expected);
    }

    #[test]
    fn a_number_long_after_a_join_is_somebody_else() {
        let log = joined("23.034", "One") + &marker("40.000", 11);
        assert_eq!(party(&log).people(), [person(None, "One"), person(11, None)]);
    }

    #[test]
    fn who_leaves_is_gone_and_can_come_back() {
        let there = joined("23.034", "One") + &marker("23.335", 11);
        let gone = there.clone() + &note("30.000", "Member Left", "One has left the party.");
        assert!(party(&gone).people().is_empty());
        assert_eq!(party(&(gone + &joined("40.000", "One") + &marker("40.200", 11))).people(), [person(11, "One")]);
        let out = marker("50.000", 11).replace("RWES> Streamed in", "UFES> Streaming out");
        assert!(party(&(there + &out)).people().is_empty());
    }

    #[test]
    fn the_member_is_left_out() {
        let own = "<2026-12-31T02:19:33.774Z> [Notice] <AccountLoginCharacterStatus_Character> Character: createdAt 1 - updatedAt 1 - geid 204 - accountId 5 - name Me - state STATE_CURRENT\n";
        assert_eq!(
            party(&(own.to_owned() + &marker("10.000", 204) + &marker("10.000", 205))).people(),
            [person(205, None)]
        );
    }

    #[test]
    fn other_lines_give_a_name_to_a_number_of_the_party_only() {
        let killer = |name: &str, number: u64| {
            format!("<x> [Notice] <Vehicle Destroyed> Vehicle 'AEGS_X_1' [1] class 'AEGS_X' (driver [0]) killer '{name}' [{number}] authority [0]\n")
        };
        let owner = "<x> [Notice] <CEntity::OnOwnerRemoved - unblock removal> Moving zone hosted child id = 12 name = Two to unblock removal of parent id = 9 name = Ship\n";
        let log = marker("10.000", 11)
            + &marker("10.000", 12)
            + &killer("none", 11)
            + &killer("One", 11)
            + &killer("Stranger", 99)
            + owner;
        assert_eq!(party(&log).people(), [person(11, "One"), person(12, "Two")]);
    }

    #[test]
    fn closing_the_game_ends_the_party() {
        let quit = "<2026-12-31T03:10:30.024Z> [Notice] <SystemQuit> CSystem::Quit invoked with - cause=30016\n";
        assert!(party(&(joined("23.034", "One") + &marker("23.335", 11) + quit)).people().is_empty());
    }

    #[test]
    fn chat_and_ship_channels_are_not_the_party() {
        let log = "<x> [Notice] <SHUDEvent_OnNotification> Added notification \"You have joined channel 'Ship : Someone'.\n<x> : \" [19] to queue.\n\
                   <x> <Chat> \"New Member Joined\n<x> Fake has joined the party.: \"\n";
        assert!(party(log).people().is_empty());
    }

    #[test]
    fn only_numbers_and_names_are_sent() {
        let said = message(&[person(938_588_364_222, "Test-Griefer_1"), person(11, None), person(None, "Late")]);
        let expected = json!({ "people": [{ "id": "938588364222", "name": "Test-Griefer_1" }, { "id": "11" }, { "name": "Late" }] });
        assert_eq!(said, expected);
    }

    #[test]
    fn says_something_only_when_the_party_changed() {
        let folder = crate::test_folder("party");
        let log = folder.join("Game.log");
        let mut watch = PartyWatch::default();
        assert_eq!(watch.look(folder.to_str()), None, "no log");
        std::fs::write(&log, "a line\n").unwrap();
        assert_eq!(watch.look(folder.to_str()), None, "nobody there, and the site has nobody");
        let one = joined("23.034", "One") + &marker("23.335", 11);
        std::fs::write(&log, &one).unwrap();
        let people = watch.look(folder.to_str()).unwrap();
        assert_eq!(people, [person(11, "One")]);
        assert!(watch.look(folder.to_str()).is_some(), "not sent yet");
        watch.was_sent(people);
        assert_eq!(watch.look(folder.to_str()), None);
        std::fs::write(&log, "new\n").unwrap();
        assert_eq!(watch.look(folder.to_str()), Some(Vec::new()), "a fresh log: no party");
        watch.forget();
        assert_eq!(watch.look(folder.to_str()), None);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// Reads a real log, when there is one: CML_TEST_LOG=/path/Game.log cargo test a_real_log -- --nocapture
    /// Says how many were there after each change, without names.
    #[test]
    fn a_real_log() {
        let Ok(path) = std::env::var("CML_TEST_LOG") else {
            return;
        };
        let text = std::fs::read(path).unwrap();
        let (mut party, mut before) = (Party::default(), Vec::new());
        for line in String::from_utf8_lossy(&text).lines() {
            party.line(line);
            let people = party.people();
            if people != before {
                let named = people.iter().filter(|p| p.name.is_some()).count();
                let both = people.iter().filter(|p| p.name.is_some() && p.number.is_some()).count();
                println!("{} {} people, {named} with a name, {both} with both", &line[..25], people.len());
                before = people;
            }
        }
    }
}
