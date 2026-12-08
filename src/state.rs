//! What meridian remembers between runs: city tabs, theme, map, seconds and
//! alarms, in one JSON file saved on every change (cerne's store). Copies
//! running side by side share the file and pick up each other's changes,
//! and so does the message `meridian page` leaves there.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use cerne::store::{Origin, Persist};
use chrono::{DateTime, NaiveTime, Utc};
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::pager::Page;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub theme: String,
    pub map_style: String,
    pub seconds: bool,
    pub weather: bool,
    /// The weather scene in the clock's corner.
    #[serde(default)]
    pub weather_fx: bool,
    /// The weather scene moves; absent in older files, which always animated.
    #[serde(default = "fx_live_on")]
    pub weather_fx_live: bool,
    /// The temperature shows under the weather scene.
    pub weather_fx_temperature: bool,
    /// City of the local time tab, for its weather.
    pub home: Option<SavedCity>,
    /// Secret iCal address (or .ics file) of the calendar.
    pub calendar: Option<String>,
    /// Events come from the macOS Calendar app.
    pub mac_calendar: bool,
    /// Minutes before an event its reminder rings; 0 is off.
    pub reminder: u32,
    /// Event occurrences whose reminder already rang.
    pub rung: Vec<String>,
    /// Whether the map shows, on every tab. Absent from files saved while
    /// each tab had its own switch: see `State::shows_map`.
    pub map: Option<bool>,
    /// The local time tab's own map switch, in those older files.
    #[serde(skip_serializing)]
    pub local_map: Option<bool>,
    /// Tab on screen: 0 is the local time, then one per city.
    pub active: usize,
    pub cities: Vec<SavedCity>,
    pub alarms: Vec<SavedAlarm>,
    /// Alarms and reminders currently ringing, shared across copies so every
    /// screen flashes together and dismissing on one silences the rest.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ringing: Vec<SavedAlarm>,
    /// The message sent with `meridian page`, until it is dismissed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<Page>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            theme: String::new(),
            map_style: String::new(),
            seconds: true,
            weather: true,
            weather_fx: false,
            weather_fx_live: true,
            weather_fx_temperature: false,
            home: None,
            calendar: None,
            mac_calendar: false,
            reminder: 5,
            rung: Vec::new(),
            map: None,
            local_map: None,
            active: 0,
            cities: Vec::new(),
            alarms: Vec::new(),
            ringing: Vec::new(),
            page: None,
        }
    }
}

/// Older state files predate the still weather scene: theirs moved.
fn fx_live_on() -> bool {
    true
}

impl State {
    /// Whether the map shows. Files saved while each tab had its own switch
    /// keep the one of the tab that was on screen.
    pub fn shows_map(&self) -> bool {
        self.map
            .unwrap_or_else(|| match self.active.checked_sub(1) {
                None => self.local_map.unwrap_or(true),
                Some(city) => self
                    .cities
                    .get(city)
                    .and_then(|saved| saved.map)
                    .unwrap_or(true),
            })
    }
}

/// A city tab. The name and position find the city again; region and
/// country are there for whoever reads the file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedCity {
    pub name: String,
    #[serde(default)]
    pub region: String,
    #[serde(default)]
    pub country: String,
    pub lat: f64,
    pub lon: f64,
    /// The tab's own map switch, in files saved before there was one for all.
    #[serde(default, skip_serializing)]
    pub map: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedAlarm {
    pub time: NaiveTime,
    /// IANA zone name; absent for the computer's own time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    #[serde(default)]
    pub place: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub daily: bool,
    #[serde(default)]
    pub timer: bool,
    /// When it rings next; absent while switched off.
    #[serde(default)]
    pub next: Option<DateTime<Utc>>,
    /// Link of the event a snoozed reminder is for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

/// Keeps the state file and the app in step. The file holds the calendar's
/// secret address, so only its owner can read it.
pub type Store = cerne::store::Store<State>;

/// `$XDG_CONFIG_HOME/meridian/state.json`, or `~/.config/...`, or `%APPDATA%\...`.
pub fn default_path() -> Option<PathBuf> {
    cerne::store::default_path("meridian")
}

/// Puts `page` in the state file at `path`, or takes the one there down,
/// and leaves the rest of the file as it was: the meridian running picks it
/// up within a second, and one started later finds it there. A file that is
/// not a state is left alone.
pub fn send_page(path: &Path, page: Option<&Page>) -> io::Result<()> {
    let not_a_state = |detail: String| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("not a meridian state file ({detail})"),
        )
    };
    let mut state = match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|error| not_a_state(error.to_string()))?,
        // No file, no page to take down.
        Err(error) if error.kind() == io::ErrorKind::NotFound && page.is_none() => return Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            serde_json::Value::Object(serde_json::Map::new())
        }
        Err(error) => return Err(error),
    };
    let Some(fields) = state.as_object_mut() else {
        return Err(not_a_state("no fields".into()));
    };
    if page.is_none() && !fields.contains_key("page") {
        return Ok(());
    }
    match page {
        Some(page) => {
            let page = serde_json::to_value(page).map_err(io::Error::other)?;
            fields.insert("page".into(), page);
        }
        None => {
            fields.remove("page");
        }
    }
    let text = serde_json::to_string_pretty(&state).map_err(io::Error::other)? + "\n";
    write_atomically(path, &text)
}

/// Writes `text` to a file beside `path`, renamed over it once whole, as
/// the store does: the copies reading it never see half of it, and, as it
/// can hold the calendar's secret address, only its owner can read it.
fn write_atomically(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temporary = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&temporary)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    fs::rename(&temporary, path)
}

/// The tab on screen is restored only at start: copies running side by side
/// each keep their own.
impl Persist for App {
    type State = State;

    fn state(&self) -> State {
        App::state(self)
    }

    fn restore(&mut self, state: &State, origin: Origin) {
        App::restore(self, state, origin == Origin::Start);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;
    use crate::alarm::When;
    use crate::cities;
    use crate::i18n::Lang;
    use crate::theme;
    use crate::zone::Zone;
    use chrono::{Duration, NaiveDate};

    fn now() -> DateTime<Utc> {
        NaiveDate::from_ymd_opt(2026, 9, 25)
            .unwrap()
            .and_hms_opt(12, 0, 0)
            .unwrap()
            .and_utc()
    }

    fn app() -> App {
        App::new(Lang::En, Zone::City(chrono_tz::UTC))
    }

    /// A state file path in a fresh directory of its own.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("meridian-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join("state.json")
    }

    fn open(path: &Path) -> (App, Store) {
        let mut app = app();
        let mut store = Store::new(path.to_owned());
        store.load(&mut app);
        (app, store)
    }

    fn city(query: &str) -> crate::cities::City {
        cities::db().search(query, 1)[0]
    }

    #[test]
    fn everything_comes_back_after_a_restart() {
        let path = scratch("restart");
        let (mut first, mut store) = open(&path);
        first.open_city(city("Tokyo"));
        first.open_city(city("London"));
        first.theme = theme::find("Tokyo Night").unwrap();
        first.add_alarm(When::In(Duration::minutes(5)), "Tea".into(), now());
        store.sync(&mut first).unwrap();

        let (second, _) = open(&path);
        assert_eq!(second.state(), first.state());
        assert_eq!(second.city().map(|c| c.name), Some("London"));
        assert_eq!(second.alarms.list()[0].label, "Tea");
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn copies_running_side_by_side_share_their_changes() {
        let path = scratch("share");
        let (mut left, mut left_store) = open(&path);
        let (mut right, mut right_store) = open(&path);
        left_store.sync(&mut left).unwrap();
        right_store.sync(&mut right).unwrap();

        left.open_city(city("Lima"));
        left_store.sync(&mut left).unwrap();
        right_store.sync(&mut right).unwrap();
        assert_eq!(
            right.city().map(|c| c.name),
            Some("Lima"),
            "the city opened on the left shows up on the right, in place of local time"
        );
        left.open_city(city("Tokyo"));
        left_store.sync(&mut left).unwrap();
        right_store.sync(&mut right).unwrap();
        assert_eq!(right.tabs.len(), 3);
        assert_eq!(
            right.city().map(|c| c.name),
            Some("Lima"),
            "but each copy keeps its own city on screen"
        );
        left.active = 1;

        right.theme = theme::find("Dracula").unwrap();
        right.add_alarm(When::In(Duration::minutes(1)), "Call".into(), now());
        right_store.sync(&mut right).unwrap();
        left_store.sync(&mut left).unwrap();
        assert_eq!(theme::THEMES[left.theme].name, "Dracula");
        assert_eq!(left.alarms.list()[0].label, "Call");
        assert_eq!(left.city().map(|c| c.name), Some("Lima"));
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn writes_only_when_something_changed() {
        let path = scratch("quiet");
        let (mut app, mut store) = open(&path);
        store.sync(&mut app).unwrap();
        assert!(path.exists());
        fs::remove_file(&path).unwrap();
        store.sync(&mut app).unwrap();
        assert!(!path.exists(), "nothing changed, nothing written");
        app.show_seconds = false;
        store.sync(&mut app).unwrap();
        assert!(path.exists());
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn sets_a_broken_file_aside_instead_of_losing_it() {
        let path = scratch("broken");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "{ not json").unwrap();
        let (mut app, mut store) = open(&path);
        assert_eq!(app.tabs.len(), 1);
        let broken = path.with_extension("json.broken");
        assert_eq!(fs::read_to_string(&broken).unwrap(), "{ not json");
        store.sync(&mut app).unwrap();
        assert!(serde_json::from_str::<State>(&fs::read_to_string(&path).unwrap()).is_ok());
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn reads_files_missing_newer_fields() {
        let state: State =
            serde_json::from_str(r#"{"cities": [{"name": "Tokyo", "lat": 35.69, "lon": 139.69}]}"#)
                .unwrap();
        assert!(state.seconds && state.shows_map());
        let mut app = app();
        app.restore(&state, true);
        assert_eq!(app.tabs[1].city.map(|c| c.name), Some("Tokyo"));
    }

    #[test]
    fn files_with_a_map_switch_per_tab_keep_the_one_on_screen() {
        let old = |active: usize, local: bool, tokyo: bool| -> State {
            let text = format!(
                r#"{{"active": {active}, "local_map": {local}, "cities":
                    [{{"name": "Tokyo", "lat": 35.69, "lon": 139.69, "map": {tokyo}}}]}}"#
            );
            serde_json::from_str(&text).unwrap()
        };
        assert!(!old(1, true, false).shows_map());
        assert!(old(1, false, true).shows_map());
        assert!(!old(0, false, true).shows_map());
        let mut app = app();
        app.restore(&old(1, true, false), true);
        assert!(!app.show_map);
        let text = serde_json::to_string(&app.state()).unwrap();
        assert!(
            text.contains(r#""map":false"#) && !text.contains("local_map"),
            "{text}"
        );
    }

    fn lunch() -> Page {
        Page {
            text: "Lunch is ready".into(),
            sent: now(),
            until: None,
            link: None,
        }
    }

    fn json(path: &Path) -> serde_json::Value {
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn a_page_from_the_command_line_reaches_the_copy_running() {
        let path = scratch("page");
        let (mut running, mut store) = open(&path);
        running.open_city(city("Tokyo"));
        running.add_alarm(When::In(Duration::minutes(5)), "Tea".into(), now());
        store.sync(&mut running).unwrap();
        let before = json(&path);
        assert!(before.get("page").is_none(), "no page, no field");

        send_page(&path, Some(&lunch())).unwrap();
        let mut after = json(&path);
        assert_eq!(after["page"]["text"], "Lunch is ready");
        after.as_object_mut().unwrap().remove("page");
        assert_eq!(after, before, "nothing else in the file changes");

        store.sync(&mut running).unwrap();
        assert_eq!(running.page, Some(lunch()));
        assert!(running.take_bell(), "it beeps as it comes in");
        assert_eq!(running.city().map(|c| c.name), Some("Tokyo"));
        store.sync(&mut running).unwrap();
        assert!(!running.take_bell(), "once");

        send_page(&path, None).unwrap();
        store.sync(&mut running).unwrap();
        assert!(running.page.is_none(), "--clear takes it down");
        assert!(!running.take_bell());
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_page_brings_its_link_along() {
        let path = scratch("link");
        send_page(&path, Some(&lunch())).unwrap();
        assert!(
            json(&path)["page"].get("link").is_none(),
            "no link, no field"
        );

        let menu = "https://example.com/menu";
        let page = Page {
            link: Some(menu.into()),
            ..lunch()
        };
        send_page(&path, Some(&page)).unwrap();
        assert_eq!(json(&path)["page"]["link"], menu);
        let (running, _) = open(&path);
        assert_eq!(running.page, Some(page));
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_page_waits_for_meridian_to_start() {
        let path = scratch("waiting");
        send_page(&path, Some(&lunch())).unwrap();
        let (mut app, _) = open(&path);
        assert_eq!(app.page, Some(lunch()));
        assert!(!app.take_bell(), "no beep for what was there at the start");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "only its owner reads it");
        }
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn leaves_alone_a_file_that_is_not_a_state() {
        let path = scratch("not-a-state");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        for text in ["{ not json", "[1, 2]"] {
            fs::write(&path, text).unwrap();
            let error = send_page(&path, Some(&lunch())).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
        }
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn ringing_alarms_flash_and_dismiss_across_copies() {
        use ratatui::crossterm::event::{KeyCode, KeyEvent};

        let path = scratch("ringing");
        let (mut left, mut left_store) = open(&path);
        let (mut right, mut right_store) = open(&path);
        left.add_alarm(When::In(Duration::minutes(1)), "Jantar".into(), now());
        left_store.sync(&mut left).unwrap();
        right_store.sync(&mut right).unwrap();
        assert!(
            json(&path).get("ringing").is_none(),
            "idle state omits ringing"
        );

        let due = now() + Duration::minutes(1);
        left.tick(due);
        assert_eq!(left.ringing.len(), 1);
        assert!(left.take_bell());
        left_store.sync(&mut left).unwrap();

        right_store.sync(&mut right).unwrap();
        assert_eq!(
            right.ringing.len(),
            1,
            "the other copy flashes the same alarm"
        );
        assert_eq!(right.ringing[0].label, "Jantar");
        assert!(right.take_bell(), "and rings its bell once");
        right_store.sync(&mut right).unwrap();
        assert!(!right.take_bell());

        // Dismissing on one copy silences every other copy too.
        right.on_key(KeyEvent::from(KeyCode::Char(' ')), due);
        assert!(right.ringing.is_empty());
        right_store.sync(&mut right).unwrap();
        left_store.sync(&mut left).unwrap();
        assert!(left.ringing.is_empty());
        assert!(json(&path).get("ringing").is_none());

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn snoozing_a_ringing_alarm_syncs_to_other_copies() {
        use ratatui::crossterm::event::{KeyCode, KeyEvent};

        let path = scratch("snooze");
        let (mut left, mut left_store) = open(&path);
        let (mut right, mut right_store) = open(&path);
        left.add_alarm(When::In(Duration::minutes(1)), "Call".into(), now());
        left_store.sync(&mut left).unwrap();
        right_store.sync(&mut right).unwrap();

        let due = now() + Duration::minutes(1);
        left.tick(due);
        left_store.sync(&mut left).unwrap();
        right_store.sync(&mut right).unwrap();
        assert_eq!(right.ringing.len(), 1);

        right.on_key(KeyEvent::from(KeyCode::Char('z')), due);
        right_store.sync(&mut right).unwrap();
        left_store.sync(&mut left).unwrap();
        assert!(left.ringing.is_empty(), "snoozing stops ringing everywhere");
        assert_eq!(left.alarms.list().len(), 1);
        assert!(left.alarms.list()[0].label.contains("Call"));

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
